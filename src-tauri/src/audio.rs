//! Sample playback (crate `rodio`). The output stream lives on a dedicated thread because it
//! is not `Send`; commands arrive through a channel.
//!
//! The stream is opened on demand and closed as soon as playback ends. Holding an idle ALSA
//! stream open for the whole session makes cpal spam `alsa::poll() returned POLLERR` whenever
//! the device is suspended or taken over (PipeWire, sleep, headphones unplugged).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

use rodio::buffer::SamplesBuffer;
use rodio::{OutputStream, OutputStreamHandle, Sink};

use crate::wav::WavFile;

enum Cmd {
    Play(PathBuf),
    Stop,
}

pub struct Player {
    tx: Mutex<Sender<Cmd>>,
}

/// An open output stream with the sink playing on it. Dropped together when playback ends.
struct Playing {
    _stream: OutputStream,
    sink: Sink,
}

/// How often the thread checks whether the current sample has finished, to close the stream.
const IDLE_POLL: Duration = Duration::from_millis(200);

fn start(path: &Path) -> Result<Playing, String> {
    let src = load(path)?;
    let (stream, handle): (OutputStream, OutputStreamHandle) =
        OutputStream::try_default().map_err(|e| format!("no audio output device: {e}"))?;
    let sink = Sink::try_new(&handle).map_err(|e| format!("cannot open audio sink: {e}"))?;
    sink.append(src);
    Ok(Playing { _stream: stream, sink })
}

impl Player {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let mut playing: Option<Playing> = None;
                loop {
                    // Block while idle; poll while playing so the stream is released when done.
                    let cmd = match &playing {
                        None => match rx.recv() {
                            Ok(c) => Some(c),
                            Err(_) => return,
                        },
                        Some(p) => match rx.recv_timeout(IDLE_POLL) {
                            Ok(c) => Some(c),
                            Err(RecvTimeoutError::Timeout) => {
                                if p.sink.empty() {
                                    playing = None;
                                }
                                None
                            }
                            Err(RecvTimeoutError::Disconnected) => return,
                        },
                    };
                    let Some(cmd) = cmd else { continue };
                    if let Some(p) = playing.take() {
                        p.sink.stop();
                    }
                    if let Cmd::Play(path) = cmd {
                        match start(&path) {
                            Ok(p) => playing = Some(p),
                            Err(e) => eprintln!("tontools: {e}"),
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
