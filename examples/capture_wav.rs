use ruhear::{rucallback, RUBuffers, RUHear};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;
use std::io::{self, Write};
use hound;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Create a vector to store all audio data
    let audio_data = Arc::new(Mutex::new(Vec::<f32>::new()));
    let audio_data_clone = audio_data.clone();
    
    let callback = move |audio_buffers: RUBuffers| {
        println!("Channels: {:?}", audio_buffers.len());
        println!("Samples: {:?}", audio_buffers[0].len());
        
        // For simplicity, we'll use the first channel
        if let Some(first_channel) = audio_buffers.first() {
            let mut data = audio_data_clone.lock().unwrap();
            data.extend_from_slice(first_channel);
        }
    };
    
    let callback = rucallback!(callback);
    let mut ruhear = RUHear::new(callback);
    
    println!("Starting audio capture...");
    ruhear.start()?;
    
    println!("Press Enter to stop recording...");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    
    println!("Stopping audio capture...");
    ruhear.stop()?;
    
    // Get the captured audio data
    let captured_audio = audio_data.lock().unwrap();
    let samples: Vec<f32> = captured_audio.clone();
    
    if samples.is_empty() {
        println!("No audio data captured!");
        return Ok(());
    }
    
    println!("Captured {} samples", samples.len());
    
    // Save to WAV file
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48000, // Assuming 48kHz sample rate
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    
    let mut writer = hound::WavWriter::create("system_audio.wav", spec)?;
    
    // Convert f32 samples to i16 and write to WAV
    for sample in samples {
        // Convert f32 (-1.0 to 1.0) to i16 (-32768 to 32767)
        let i16_sample = (sample * 32767.0) as i16;
        writer.write_sample(i16_sample)?;
    }
    
    writer.finalize()?;
    println!("Audio saved to system_audio.wav");
    
    Ok(())
} 