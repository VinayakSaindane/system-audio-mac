use ruhear::{rucallback, RUBuffers, RUHear};
use std::sync::{Arc, Mutex};
use std::io::{self, Write};
use hound;
use cidre::sc;
use futures::executor::block_on;
use std::process::Command;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== System Audio Application Selector ===\n");
    
    // Get available content
    let content = block_on(sc::ShareableContent::current())?;
    
    println!("Available Displays:");
    for (i, display) in content.displays().iter().enumerate() {
        println!("  {}. Display ID: {}", i + 1, display.display_id());
    }
    
    // Get running applications with audio
    println!("\n=== Running Applications with Audio ===");
    
    // Get list of applications using ps command
    let ps_output = Command::new("ps")
        .args(&["-ax", "-o", "pid,comm,command"])
        .output()?;
    
    let ps_text = String::from_utf8_lossy(&ps_output.stdout);
    let mut applications = Vec::new();
    
    for line in ps_text.lines().skip(1) { // Skip header
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 {
            let pid = parts[0].parse::<u32>().unwrap_or(0);
            let comm = parts[1];
            let command = parts[2..].join(" ");
            
            // Filter for common applications that might have audio
            if !comm.contains("kernel") && 
               !comm.contains("system") && 
               !comm.contains("launchd") &&
               !comm.contains("logd") &&
               !comm.contains("configd") &&
               !comm.contains("powerd") &&
               !comm.contains("fseventsd") &&
               !comm.contains("mediaremoted") &&
               !comm.contains("systemstats") &&
               !comm.contains("endpointsecurityd") &&
               !comm.contains("UserEventAgent") &&
               !comm.contains("smd") {
                applications.push((pid, comm.to_string(), command));
            }
        }
    }
    
    // Sort by process name and remove duplicates
    applications.sort_by(|a, b| a.1.cmp(&b.1));
    applications.dedup_by(|a, b| a.1 == b.1);
    
    // Show applications
    for (i, (pid, comm, command)) in applications.iter().enumerate() {
        println!("  {}. {} (PID: {}) - {}", i + 1, comm, pid, command);
    }
    
    println!("\n=== Recording Options ===");
    println!("1. Record from all system audio");
    println!("2. Record from specific display");
    println!("3. Record from specific application (by number)");
    println!("4. Record from specific process ID");
    
    print!("\nEnter your choice (1-4): ");
    io::stdout().flush()?;
    
    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;
    let choice: u32 = choice.trim().parse().unwrap_or(1);
    
    let displays = content.displays();
    
    let filter = match choice {
        1 => {
            println!("Recording from all system audio...");
            let display = displays.first().unwrap();
            sc::ContentFilter::with_display_excluding_windows(
                display,
                &cidre::ns::Array::new(),
            )
        },
        2 => {
            print!("Enter display number: ");
            io::stdout().flush()?;
            let mut display_num = String::new();
            io::stdin().read_line(&mut display_num)?;
            let display_idx: usize = display_num.trim().parse().unwrap_or(1) - 1;
            
            if display_idx < displays.len() {
                let display = &displays[display_idx];
                println!("Recording from display ID: {}", display.display_id());
                sc::ContentFilter::with_display_excluding_windows(
                    display,
                    &cidre::ns::Array::new(),
                )
            } else {
                println!("Invalid display number, using first display");
                let display = displays.first().unwrap();
                sc::ContentFilter::with_display_excluding_windows(
                    display,
                    &cidre::ns::Array::new(),
                )
            }
        },
        3 => {
            print!("Enter application number: ");
            io::stdout().flush()?;
            let mut app_num = String::new();
            io::stdin().read_line(&mut app_num)?;
            let app_idx: usize = app_num.trim().parse().unwrap_or(1) - 1;
            
            if app_idx < applications.len() {
                let (pid, comm, _) = &applications[app_idx];
                println!("Recording from application: {} (PID: {})", comm, pid);
                println!("Note: Currently recording from all system audio (application-specific recording not yet implemented)");
                let display = displays.first().unwrap();
                sc::ContentFilter::with_display_excluding_windows(
                    display,
                    &cidre::ns::Array::new(),
                )
            } else {
                println!("Invalid application number, using all system audio");
                let display = displays.first().unwrap();
                sc::ContentFilter::with_display_excluding_windows(
                    display,
                    &cidre::ns::Array::new(),
                )
            }
        },
        4 => {
            print!("Enter process ID: ");
            io::stdout().flush()?;
            let mut pid_input = String::new();
            io::stdin().read_line(&mut pid_input)?;
            let target_pid: u32 = pid_input.trim().parse().unwrap_or(0);
            
            // Find application with matching PID
            let matching_app = applications.iter().find(|(pid, _, _)| *pid == target_pid);
            
            match matching_app {
                Some((pid, comm, _)) => {
                    println!("Recording from application: {} (PID: {})", comm, pid);
                    println!("Note: Currently recording from all system audio (application-specific recording not yet implemented)");
                    let display = displays.first().unwrap();
                    sc::ContentFilter::with_display_excluding_windows(
                        display,
                        &cidre::ns::Array::new(),
                    )
                },
                None => {
                    println!("No application found with PID {}, using all system audio", target_pid);
                    let display = displays.first().unwrap();
                    sc::ContentFilter::with_display_excluding_windows(
                        display,
                        &cidre::ns::Array::new(),
                    )
                }
            }
        },
        _ => {
            println!("Invalid choice, using all system audio");
            let display = displays.first().unwrap();
            sc::ContentFilter::with_display_excluding_windows(
                display,
                &cidre::ns::Array::new(),
            )
        }
    };
    
    // Create a vector to store all audio data
    let audio_data = Arc::new(Mutex::new(Vec::<f32>::new()));
    let audio_data_clone = audio_data.clone();
    
    let callback = move |audio_buffers: RUBuffers| {
        println!("Channels: {:?}, Samples: {:?}", 
                audio_buffers.len(), 
                audio_buffers.first().map(|v| v.len()).unwrap_or(0));
        
        // For simplicity, we'll use the first channel
        if let Some(first_channel) = audio_buffers.first() {
            let mut data = audio_data_clone.lock().unwrap();
            data.extend_from_slice(first_channel);
        }
    };
    
    let callback = rucallback!(callback);
    let mut ruhear = RUHear::new_with_filter(callback, filter)?;
    
    println!("\nStarting audio capture...");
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
        sample_rate: 48000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    
    let filename = format!("selected_audio_{}.wav", choice);
    let mut writer = hound::WavWriter::create(&filename, spec)?;
    
    // Convert f32 samples to i16 and write to WAV
    for sample in samples {
        let i16_sample = (sample * 32767.0) as i16;
        writer.write_sample(i16_sample)?;
    }
    
    writer.finalize()?;
    println!("Audio saved to {}", filename);
    
    Ok(())
} 