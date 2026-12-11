//! The window: an event loop that draws the page. Editor and UI come later.

use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::wayland::WindowAttributesExtWayland,
    window::{Window, WindowId},
};

use crate::render::{Renderer, gpu::Gpu};

/// How Saf3D was started.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    Gallery,
    New,
    Kept(String),
}

pub fn run(start: Start) -> anyhow::Result<()> {
    let el = EventLoop::new()?;
    let mut app = App {
        _start: start,
        gpu: None,
        renderer: None,
        error: None,
    };
    el.run_app(&mut app)?;
    // The window goes at once.
    app.renderer = None;
    app.gpu = None;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct App {
    _start: Start,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    error: Option<anyhow::Error>,
}

impl App {
    fn draw(&mut self) {
        let (Some(gpu), Some(renderer)) = (&self.gpu, &mut self.renderer) else {
            return;
        };
        let size = gpu.window.inner_size();
        renderer.set_scale(gpu.window.scale_factor() as f32);
        renderer.clear((size.width, size.height));
        gpu.present();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Saf3D")
            .with_name("saf3d", "saf3d")
            .with_inner_size(LogicalSize::new(960.0, 680.0));
        match Gpu::create(el, attrs).and_then(|(gpu, gl)| Ok((gpu, Renderer::new(gl)?))) {
            Ok((gpu, renderer)) => {
                gpu.window.request_redraw();
                self.gpu = Some(gpu);
                self.renderer = Some(renderer);
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(gpu) = &self.gpu {
                    gpu.resize(s.width, s.height);
                    gpu.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }
}
