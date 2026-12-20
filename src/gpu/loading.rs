//! One main-thread native window and event loop, before any mount/data work.
//! CPU parsing/texture IO stays on a worker; Rc UI and GPU handoff stay here.
use super::*;
use crate::entry::StartupProgress;
use std::sync::mpsc;
use winit::event_loop::ControlFlow;
#[path = "loading_canvas.rs"]
mod loading_canvas;

type Loader = Box<dyn FnOnce(StartupProgress) -> Result<Setup, String> + Send>;

pub(crate) fn run(loader: impl FnOnce(StartupProgress) -> Result<Setup, String> + Send + 'static) -> Result<(), String> {
    let override_value = match std::env::var("AOWW_LOADING_BACKEND") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(format!("invalid AOWW_LOADING_BACKEND: {error}")),
    };
    let portable = portable_backend(override_value.as_deref())?;
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut shell = Shell {
        window: None,
        loader: Some(Box::new(loader)),
        rx: None,
        worker: None,
        game: None,
        progress: StartupProgress::new(),
        error: None,
        portable,
        canvas: None,
        portable_failed: false,
        close_requested: false,
        #[cfg(feature = "accessibility")]
        accessibility: None,
    };
    event_loop.run_app(&mut shell).map_err(|e| e.to_string())?;
    match shell.error.take().or_else(|| shell.game.as_mut().and_then(|game| game.error.take())) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

struct Shell {
    window: Option<Arc<Window>>,
    loader: Option<Loader>,
    rx: Option<mpsc::Receiver<Result<Loaded, String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
    game: Option<Box<App>>,
    progress: StartupProgress,
    error: Option<String>,
    portable: bool,
    canvas: Option<loading_canvas::LoadingCanvas>,
    portable_failed: bool,
    close_requested: bool,
    #[cfg(feature = "accessibility")]
    accessibility: Option<accessibility::Bridge>,
}

impl Shell {
    fn paint(&mut self) -> bool {
        if let Some(window) = self.window.clone() {
            let text = match &self.error {
                Some(error) => format!("Loading failed\n\n{error}\n\nPress Escape or close the window to exit."),
                None => self.progress.text(),
            };
            let title = text.lines().take(4).collect::<Vec<_>>().join(" - ");
            window.set_title(&title);
            if self.portable {
                if self.portable_failed {
                    native_text(&window, &text);
                    return false;
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if self.canvas.is_none() {
                        self.canvas = Some(loading_canvas::LoadingCanvas::new(window.clone())?);
                    }
                    self.canvas.as_mut().ok_or("loading canvas unavailable")?.draw(&text)
                }))
                .unwrap_or_else(|_| Err("loading GPU backend panicked; see stderr for diagnostic evidence".into()));
                match result {
                    Ok(painted) => return painted,
                    Err(error) => {
                        eprintln!("loading display failed: {error}");
                        self.canvas = None;
                        self.portable_failed = true;
                        self.error = Some(error.clone());
                        self.progress.cancel();
                        window.set_title(&format!("Age of World Wars - Loading display error: {error} - Escape to exit"));
                        native_text(&window, &format!("Loading display failed\n\n{error}\n\nClose the window or press Escape to exit."));
                        return false;
                    }
                }
            }
            if window.inner_size().width == 0 || window.inner_size().height == 0 {
                return false;
            }
            native_text(&window, &text);
            return true;
        }
        false
    }
    fn start(&mut self) {
        if self.error.is_some() || self.progress.cancelled() {
            return;
        }
        let Some(loader) = self.loader.take() else { return };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let progress = self.progress.clone();
        self.worker = Some(std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                progress.stage("preparing-data");
                loader(progress.clone()).and_then(|setup| load_play_assets(setup, &progress))
            }))
            .unwrap_or_else(|panic| {
                let message = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).into()))
                    .unwrap_or_else(|| "unknown loader panic".into());
                Err(format!("background loader panicked: {message}"))
            });
            progress.finish();
            let _ = tx.send(result);
        }));
    }
    fn receive(&mut self, event_loop: &ActiveEventLoop) {
        if self.worker.as_ref().is_some_and(|worker| !worker.is_finished()) {
            return;
        }
        if self.rx.is_none() {
            return;
        }
        if !self.progress.cancelled() {
            if self.window.as_ref().is_none_or(|window| window.inner_size().width == 0 || window.inner_size().height == 0) {
                return;
            }
            // Leave the completed result in the channel while minimized or
            // occluded. Close still bypasses these gates and joins/cleans up.
            if self.portable && !self.paint() {
                return;
            }
        }
        let Some(rx) = &self.rx else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("background loader disconnected".into()),
        };
        self.rx = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if self.progress.cancelled() {
            drop(result);
            if self.close_requested {
                event_loop.exit();
            }
            return;
        }
        let app = result.and_then(|loaded| {
            self.progress.stage("native-ui-and-gpu-upload");
            self.paint();
            // The old loading surface/device must be gone before the game's
            // existing renderer creates its own surface on this same HWND.
            if let Some(canvas) = self.canvas.take() {
                canvas.finish()?;
            }
            if self.portable_failed {
                return Err("loading display backend failed before game handoff".into());
            }
            let mut app = prepare_app(loaded)?;
            app.window = self.window.clone();
            #[cfg(feature = "accessibility")]
            {
                app.accessibility = self.accessibility.take();
            }
            app.initialize_window(event_loop)?;
            self.progress.finish();
            Ok(Box::new(app))
        });
        match app {
            Ok(app) => {
                self.game = Some(app);
            }
            Err(error) => {
                self.progress.finish();
                eprintln!("loading failed: {error}");
                self.error = Some(error);
                self.paint();
            }
        }
    }
    fn request_close(&mut self, event_loop: &ActiveEventLoop) {
        self.close_requested = true;
        self.progress.cancel();
        if self.worker.is_none() {
            event_loop.exit();
        } else {
            self.paint();
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // On unexpected event-loop failure there is no longer a window to pump.
        // Signal cooperative cancellation and join; never leave a publisher
        // detached after the UI owner has gone away.
        self.progress.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(game) = &mut self.game {
            game.resumed(event_loop);
            return;
        }
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Age of World Wars - Loading")
            .with_visible(false)
            .with_inner_size(winit::dpi::PhysicalSize::new(960, 540));
        match event_loop.create_window(attrs) {
            Ok(window) => {
                let window = Arc::new(window);
                #[cfg(feature = "accessibility")]
                {
                    self.accessibility = Some(accessibility::Bridge::new(event_loop, &window));
                }
                window.set_visible(true);
                self.window = Some(window);
                eprintln!("loading display backend={}", if self.portable { "wgpu" } else { "native GDI" });
                self.paint();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            Err(error) => {
                self.error = Some(error.to_string());
                event_loop.exit();
            }
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(game) = &mut self.game {
            game.window_event(event_loop, id, event);
            return;
        }
        #[cfg(feature = "accessibility")]
        if let (Some(bridge), Some(window)) = (&mut self.accessibility, &self.window) {
            bridge.adapter.process_event(window, &event);
        }
        match event {
            WindowEvent::CloseRequested => self.request_close(event_loop),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && matches!(event.physical_key, PhysicalKey::Code(KeyCode::Escape)) =>
            {
                self.request_close(event_loop)
            }
            WindowEvent::RedrawRequested => {
                if self.paint() {
                    self.start();
                }
            }
            WindowEvent::Resized(_) => {
                self.paint();
            }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(game) = &mut self.game {
            event_loop.set_control_flow(ControlFlow::Poll);
            game.about_to_wait(event_loop);
            return;
        }
        self.receive(event_loop);
        if self.game.is_none() {
            self.progress.heartbeat();
            self.paint();
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100)));
        }
    }
}

/// Normal rendering always uses the GPU canvas. If the GPU itself
/// fails, its error remains in the native title and Escape/Close still work.
fn native_text(_window: &Window, _text: &str) {}

fn portable_backend(value: Option<&str>) -> Result<bool, String> {
    match value {
        None | Some("wgpu") => Ok(true),
        Some(other) => Err(format!("unknown AOWW_LOADING_BACKEND {other:?}; use wgpu")),
    }
}

#[cfg(test)]
#[path = "loading_unit_tests.rs"]
mod tests;
