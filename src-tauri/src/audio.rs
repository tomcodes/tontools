//! Sample playback (crate `rodio`). The output stream lives on a dedicated
//! thread because it is not `Send`; commands arrive through a channel.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;

use rodio::buffer::SamplesBuffer;
use rodio::{OutputStream, Sink};

use crate::wav::WavFile;

enum Cmd {
    Play(PathBuf),
    Stop,
}

pub struct Player {
    tx: Mutex<Sender<Cmd>>,
}

impl Player {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let Ok((_stream, handle)) = OutputStream::try_default() else {
                    eprintln!("tonverk-kit: no audio output device, playback disabled");
                    for _ in rx {}
                    return;
                };
                let mut sink: Option<Sink> = None;
                for cmd in rx {
                    if let Some(s) = sink.take() {
                        s.stop();
                    }
                    if let Cmd::Play(path) = cmd {
                        match load(&path) {
                            Ok(src) => {
                                if let Ok(s) = Sink::try_new(&handle) {
                                    s.append(src);
                                    sink = Some(s);
                                }
                            }
                            Err(e) => eprintln!("tonverk-kit: {e}"),
                        }
                    }
                }
            })
            .expect("spawn audio thread");
        Self { tx: Mutex::new(tx) }
    }

    pub fn play(&self, path: &Path) {
        let _ = self.tx.lock().unwrap().send(Cmd::Play(path.to_path_buf()));
    }

    pub fn stop(&self) {
        let _ = self.tx.lock().unwrap().send(Cmd::Stop);
    }
}

fn load(path: &Path) -> Result<SamplesBuffer<f32>, String> {
    let mut wav = WavFile::open(path)?;
    let samples = wav.read_all()?;
    Ok(SamplesBuffer::new(wav.spec.channels, wav.spec.sample_rate, samples))
}
