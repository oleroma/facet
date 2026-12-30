//! Starting fast: the graphics card gets ready beside the window, not after it, and the first look at the window does
//! not wait for the card.

use crate::state::{Line, State};
#[cfg(not(target_os = "android"))]
use facet_view::gpu::most_samples;
use facet_view::gpu::{Kit, save_shaders};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where a thread leaves the shaders it makes.
pub type Built = Arc<Mutex<Option<Arc<Kit>>>>;

/// More samples than this only some graphics cards have, so the window has to ask first.
#[cfg(not(target_os = "android"))]
const SAFE_SAMPLES: u32 = 4;

/// The graphics card and the shaders for it, asked for before there is a window.
#[derive(Clone, Default)]
pub struct Early(Arc<Mutex<Option<(rune_gpu::Device, u32, Built)>>>);

impl Early {
    /// Begins to make both. The window then takes over the same card.
    #[cfg(not(target_os = "android"))]
    pub fn begin(&self, samples: u32, line: &Line) {
        let (mine, line) = (self.0.clone(), line.clone());
        rune::warm_gpu_with(rune_gpu::Features::empty(), move |device| {
            if samples > SAFE_SAMPLES {
                return;
            }
            let samples = most_samples(None, samples);
            let (device, built) = (device.clone(), Built::default());
            *mine.lock().unwrap() = Some((device.clone(), samples, built.clone()));
            // The window waits for this function, so the shaders are made on another thread.
            make(built, &line, move || Some(Kit::new(&device, samples, None)));
        });
    }

    /// The shaders for this card, made or in the making.
    pub fn take(&self, device: &rune_gpu::Device, samples: u32) -> Option<Built> {
        self.0.lock().unwrap().take().filter(|e| e.0 == *device && e.1 == samples).map(|e| e.2)
    }
}

/// Makes the shaders on a thread of their own, because it takes a moment.
pub fn make(built: Built, line: &Line, kit: impl FnOnce() -> Option<Kit> + Send + 'static) {
    /// By then the window and the previews have made the few shaders that are not in the kit.
    const ALL_MADE: Duration = Duration::from_secs(3);
    let line = line.clone();
    let run = move || {
        let Some(kit) = kit() else { return };
        *built.lock().unwrap() = Some(Arc::new(kit));
        line.tell(|_, _| {});
        save_shaders();
        std::thread::sleep(ALL_MADE);
        save_shaders();
    };
    std::thread::Builder::new().name("shaders".into()).spawn(run).expect("a thread can start");
}

/// How the last start went.
#[derive(Default)]
pub struct Launch {
    /// When a hidden Facet was asked for a window. Others count from the start of the program.
    pub asked: Option<Instant>,
    /// Whether it opened with a model.
    pub with_model: bool,
    /// The first look at the window goes without the picture, which has to wait for the graphics card.
    pub bare: bool,
    pub window: Option<Duration>,
    pub model: Option<Duration>,
}

impl Launch {
    pub fn age(&self) -> Option<Duration> {
        self.asked.map(|t| t.elapsed()).or_else(rune::process_age)
    }
    /// Says how long the last start took.
    pub fn told(&self) -> Option<String> {
        let window = self.window?.as_millis();
        Some(match self.model {
            Some(model) => format!("Started in {window} ms, model after {} ms", model.as_millis()),
            None => format!("Started in {window} ms"),
        })
    }
}

impl State {
    /// The window is on screen for the first time.
    #[cfg(not(target_os = "android"))]
    pub fn appeared(&mut self) {
        self.launch.bare = false;
        self.launch.window = self.launch.age();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_is_told_in_milliseconds() {
        let mut l = Launch::default();
        assert_eq!(l.told(), None);
        l.window = Some(Duration::from_micros(210_900));
        assert_eq!(l.told().as_deref(), Some("Started in 210 ms"));
        l.model = Some(Duration::from_millis(345));
        assert_eq!(l.told().as_deref(), Some("Started in 210 ms, model after 345 ms"));
    }
}
