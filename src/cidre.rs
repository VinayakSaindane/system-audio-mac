// Import necessary dependencies for audio capture and processing
use anyhow::Result;
use cidre::{
    arc::Retained,
    cm, define_obj_type, dispatch, objc,
    sc::{
        self,
        stream::{Output, OutputImpl},
    },
};
use futures::executor::block_on;
use std::sync::{Arc, Mutex};

// Type alias for audio buffers - represents multiple audio channels as vectors of f32 samples
type RUBuffers = Vec<Vec<f32>>;

/// Inner structure that handles the actual audio processing and callback execution
/// This is the core component that processes raw audio data from ScreenCaptureKit
#[repr(C)]
struct OutputHandlerInner {
    // Thread-safe callback function that will be called with processed audio data
    callback: Arc<Mutex<dyn FnMut(RUBuffers) + Send>>,
}

impl OutputHandlerInner {
    /// Processes raw audio sample buffer from ScreenCaptureKit and converts it to usable format
    /// This is the main audio processing pipeline that:
    /// 1. Extracts audio buffer list from the sample buffer
    /// 2. Converts raw bytes to f32 audio samples
    /// 3. Calls the user-provided callback with processed audio data
    fn process(&mut self, sample_buf: &mut cm::SampleBuf) {
        // Extract audio buffer list from the sample buffer (supports up to 2 channels)
        let audio_buf_list = sample_buf.audio_buf_list::<2>().unwrap();
        let list = audio_buf_list.list();
        let buffers = list.buffers;
        
        // Get the size of the first buffer (all buffers should have same size)
        let size = buffers[0].data_bytes_size as usize;
        let mut audio_buffers = Vec::new();
        
        // Process each audio buffer (channel)
        for buf in buffers {
            let mut data_vec = vec![];
            
            // Unsafe block to convert raw pointer to slice
            // This is necessary because we're working with C-style raw pointers from CoreMedia
            unsafe {
                let data_slice = std::slice::from_raw_parts_mut(buf.data, size);
                data_vec = data_slice.to_vec();
            }
            
            // Convert raw bytes to f32 audio samples
            // Each f32 sample is 4 bytes, so we process 4 bytes at a time
            let mut f32_data = Vec::new();
            for i in 0..data_vec.len() / 4 {
                let mut f32_bytes = [0u8; 4];
                f32_bytes.copy_from_slice(&data_vec[i * 4..i * 4 + 4]);
                // Convert bytes to f32 using little-endian byte order
                let f32_val = f32::from_le_bytes(f32_bytes);
                f32_data.push(f32_val);
            }
            audio_buffers.push(f32_data);
        }
        
        // Call the user-provided callback with processed audio data
        // This is where the actual audio processing happens in the user's code
        let mut callback = self.callback.lock().unwrap();
        callback(audio_buffers);
    }
}

// Define the Objective-C object type for the output handler
// This creates a bridge between Rust and Objective-C for ScreenCaptureKit integration
define_obj_type!(
    OutputHandler + OutputImpl,
    OutputHandlerInner,
    OUTPUT_HANDLER
);

// Implement the Output trait for OutputHandler to make it compatible with ScreenCaptureKit
impl Output for OutputHandler {}

// Implement the OutputImpl trait to handle stream output callbacks from ScreenCaptureKit
// This is where we receive audio data from the system's audio capture system
#[objc::add_methods]
impl OutputImpl for OutputHandler {
    // Callback method that gets called by ScreenCaptureKit when new sample data is available
    // This is the entry point for audio data from the system
    extern "C" fn impl_stream_did_output_sample_buf(
        &mut self,
        _cmd: Option<&cidre::objc::Sel>,
        _stream: &sc::Stream,
        sample_buf: &mut cm::SampleBuf,
        kind: sc::OutputType,
    ) {
        // Route the data based on the output type (Screen, Audio, or Microphone)
        match kind {
            sc::OutputType::Screen => {
                // Screen capture data - not handled in this audio-only implementation
            }
            sc::OutputType::Audio => {
                // Audio data - process it through our audio pipeline
                self.inner_mut().process(sample_buf);
            }
            sc::OutputType::Mic => {
                // Microphone data - not handled in this implementation
            }
        }
    }
}

/// Main RUHear struct that manages the entire audio capture system
/// This is the primary interface for users to capture system audio
pub struct RUHear {
    /// Thread-safe callback function that receives processed audio data
    pub callback: Arc<Mutex<dyn FnMut(RUBuffers) + Send>>,
    /// The ScreenCaptureKit stream that captures audio from the system
    stream: Option<Retained<cidre::sc::Stream>>,
    /// The output handler that processes audio data from the stream
    _handler: Option<Retained<OutputHandler>>,
}

impl RUHear {
    /// Creates a new RUHear instance with default settings
    /// This automatically finds the first display and captures its audio
    pub fn new(callback: Arc<Mutex<dyn FnMut(RUBuffers) + Send>>) -> Self {
        // Get the current shareable content (displays, windows, etc.)
        let content = block_on(sc::ShareableContent::current());
        
        if let Ok(content) = content {
            // Get all displays and use the first one
            let displays = content.displays().clone();
            let display = displays.first().unwrap();
            
            // Create a content filter that captures the display but excludes windows
            // This ensures we only get system audio, not application-specific audio
            let filter = sc::ContentFilter::with_display_excluding_windows(
                display,
                &cidre::ns::Array::new(),
            );
            
            // Create RUHear with the filter, panic if it fails
            Self::new_with_filter(callback, filter).unwrap_or_else(|_| {
                panic!("Unable to create RUHear with filter!")
            })
        } else {
            panic!("Unable to find displays!")
        }
    }

    /// Creates a new RUHear instance with a custom content filter
    /// This allows for more fine-grained control over what gets captured
    pub fn new_with_filter(callback: Arc<Mutex<dyn FnMut(RUBuffers) + Send>>, filter: Retained<sc::ContentFilter>) -> Result<Self, anyhow::Error> {
        // Create a serial dispatch queue for audio processing
        // This ensures audio processing happens on a dedicated thread
        let q = dispatch::Queue::serial_with_ar_pool();
        
        // Configure the stream settings
        let mut cfg = sc::StreamCfg::new();
        cfg.set_width(2);   // Set minimum width (not used for audio)
        cfg.set_height(2);  // Set minimum height (not used for audio)
        
        // Enable audio capture and include current process audio
        unsafe {
            cfg.set_captures_audio(true);
            cfg.set_excludes_current_process_audio(false);
        }
        
        // Create the output handler that will process audio data
        let handler = OutputHandler::with(OutputHandlerInner {
            callback: callback.clone(),
        });
        
        // Create the ScreenCaptureKit stream with our filter and configuration
        let stream = sc::Stream::new(&filter, &cfg);
        
        // Add our output handler to the stream for audio output
        // This connects our audio processing pipeline to the system's audio capture
        stream
            .add_stream_output(handler.as_ref(), sc::OutputType::Audio, Some(&q))
            .unwrap();
        
        // Return the configured RUHear instance
        Ok(Self {
            callback,
            stream: Some(stream),
            _handler: Some(handler),
        })
    }

    /// Starts the audio capture stream
    /// This begins capturing system audio and calling the callback with audio data
    pub fn start(&mut self) -> Result<(), anyhow::Error> {
        if let Some(stream) = self.stream.as_ref() {
            // Start the stream asynchronously and wait for completion
            match block_on(stream.start()) {
                Ok(_) => {
                    // Stream started successfully
                    // println!("Started");
                    Ok(())
                }
                Err(e) => Err(anyhow::anyhow!("Error starting stream: {:?}", e)),
            }
        } else {
            anyhow::bail!("Stream not found")
        }
    }

    /// Stops the audio capture stream
    /// This ends the audio capture and frees system resources
    pub fn stop(&mut self) -> Result<(), anyhow::Error> {
        if let Some(stream) = self.stream.take() {
            // Stop the stream asynchronously and wait for completion
            match block_on(stream.stop()) {
                Ok(_) => {
                    // Stream stopped successfully
                    // println!("Stopped");
                    Ok(())
                }
                Err(e) => Err(anyhow::anyhow!("Error stopping stream: {:?}", e)),
            }
        } else {
            anyhow::bail!("Stream not found")
        }
    }
}
