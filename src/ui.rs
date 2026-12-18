use crate::imgui_platform::ImguiPlatform;
use crate::layout::{toolbar_layout, TOOL_COUNT};
use crate::particle::ParticleType;
use crate::sandbox::Sandbox;
use crate::toolbar::{tool_button, TOOLS};
use imgui::{Condition, Context, FontSource, Slider, StyleColor, StyleVar, Window as ImWindow};
use imgui_wgpu::{Renderer, RendererConfig};
use pixels::wgpu::*;
use puffin::GlobalProfiler;
use puffin_imgui::ProfilerUi;
use std::time::Duration;
use winit::dpi::LogicalSize;
use winit::event::Event;
use winit::window::Window;

pub struct UI {
    imgui: Context,
    imgui_platform: ImguiPlatform,
    imgui_renderer: Renderer,

    should_display_ui: bool,
    should_display_fps: bool,
    should_display_profiler: bool,

    was_paused_before_popup: bool,
    empty_requested: bool,
    empty_popup_open: bool,
    profiler_ui: ProfilerUi,
}

impl UI {
    pub fn new(window: &Window, device: &Device, queue: &Queue) -> Self {
        let mut imgui = Context::create();
        let imgui_platform = ImguiPlatform::new(&mut imgui, window);
        imgui.io_mut().font_global_scale = (1.0 / imgui_platform.scale_factor()) as f32;
        imgui.fonts().add_font(&[FontSource::TtfData {
            data: include_bytes!("../Inter-SemiBold.otf"),
            size_pixels: (16.0 * imgui_platform.scale_factor()) as f32,
            config: None,
        }]);
        imgui.set_ini_filename(None);
        let imgui_renderer = Renderer::new(
            &mut imgui,
            device,
            queue,
            RendererConfig {
                texture_format: TextureFormat::Bgra8UnormSrgb,
                ..Default::default()
            },
        );

        Self {
            imgui,
            imgui_platform,
            imgui_renderer,

            should_display_ui: true,
            should_display_fps: cfg!(debug_assertions),
            should_display_profiler: false,

            was_paused_before_popup: false,
            empty_requested: false,
            empty_popup_open: false,
            profiler_ui: ProfilerUi::default(),
        }
    }

    pub fn set_scale_factor(&mut self, scale_factor: f64, device: &Device, queue: &Queue) {
        self.imgui.io_mut().font_global_scale = (1.0 / scale_factor) as f32;
        self.imgui.fonts().clear_input_data();
        self.imgui.fonts().add_font(&[FontSource::TtfData {
            data: include_bytes!("../Inter-SemiBold.otf"),
            size_pixels: (16.0 * scale_factor) as f32,
            config: None,
        }]);
        self.imgui_renderer
            .reload_font_texture(&mut self.imgui, device, queue);
    }

    pub fn toolbar_visible(&self) -> bool {
        self.should_display_ui
    }

    /// Ask to empty the sandbox: the confirmation popup opens on the next frame.
    pub fn request_empty_sandbox(&mut self) {
        self.empty_requested = true;
    }

    pub fn toggle_display_ui(&mut self) {
        self.should_display_ui = !self.should_display_ui;
    }

    pub fn toggle_display_fps(&mut self) {
        self.should_display_fps = !self.should_display_fps;
    }

    pub fn toggle_display_profiler(&mut self) {
        self.should_display_profiler = !self.should_display_profiler;
        puffin::set_scopes_on(self.should_display_profiler);
    }

    pub fn start_of_frame(&mut self, time_since_last_frame: Duration) {
        if self.should_display_profiler {
            GlobalProfiler::lock().new_frame();
        }

        self.imgui.io_mut().update_delta_time(time_since_last_frame);
    }

    pub fn prepare_render(&mut self, window: &Window) {
        self.imgui_platform
            .prepare_frame(self.imgui.io_mut(), window)
            .expect("Failed to prepare UI frame");
    }

    pub fn render(
        &mut self,
        sandbox: &mut Sandbox,
        selected_particle: &mut Option<ParticleType>,
        brush_size: &mut u8,
        game_paused: &mut bool,

        window: &Window,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        render_texture: &TextureView,
    ) {
        let ui = self.imgui.frame();

        // Setup styles
        let foreground_color1 = [
            (230.0 / 255.0f32),
            (230.0 / 255.0f32),
            (230.0 / 255.0f32),
            0.95,
        ];
        let background_color1 = [
            (43.0 / 255.0f32),
            (43.0 / 255.0f32),
            (43.0 / 255.0f32),
            0.95,
        ];
        let foreground_color2 = [
            (80.0 / 255.0f32),
            (80.0 / 255.0f32),
            (80.0 / 255.0f32),
            0.95,
        ];
        let background_color2 = [
            (60.0 / 255.0f32),
            (60.0 / 255.0f32),
            (60.0 / 255.0f32),
            0.95,
        ];
        let style1 = [
            ui.push_style_color(StyleColor::Button, background_color1),
            ui.push_style_color(StyleColor::ButtonActive, background_color1),
            ui.push_style_color(StyleColor::ButtonHovered, background_color1),
            ui.push_style_color(StyleColor::CheckMark, foreground_color1),
            ui.push_style_color(StyleColor::FrameBg, background_color1),
            ui.push_style_color(StyleColor::FrameBgActive, background_color1),
            ui.push_style_color(StyleColor::FrameBgHovered, background_color1),
            ui.push_style_color(StyleColor::ScrollbarBg, background_color2),
            ui.push_style_color(StyleColor::ScrollbarGrab, foreground_color2),
            ui.push_style_color(StyleColor::ScrollbarGrabActive, foreground_color2),
            ui.push_style_color(StyleColor::ScrollbarGrabHovered, foreground_color2),
            ui.push_style_color(StyleColor::SliderGrab, foreground_color1),
            ui.push_style_color(StyleColor::SliderGrabActive, foreground_color1),
        ];
        let mut style2 = vec![
            ui.push_style_var(StyleVar::FrameRounding(4.0)),
            ui.push_style_var(StyleVar::WindowBorderSize(0.0)),
            ui.push_style_var(StyleVar::WindowMinSize([1.0, 1.0])),
            ui.push_style_var(StyleVar::WindowPadding([0.0, 0.0])),
        ];

        // Draw the toolbar along the bottom of the window. It spans the whole strip so that
        // clicks anywhere on it go to the UI, not the sandbox.
        let window_size: LogicalSize<f32> = window.inner_size().to_logical(window.scale_factor());
        let mut toolbar_height = 0.0;
        if self.should_display_ui {
            let layout = toolbar_layout(window_size.width, TOOL_COUNT);
            toolbar_height = layout.height;
            let empty_requested = &mut self.empty_requested;
            ImWindow::new("toolbar_window")
                .position([0.0, window_size.height - layout.height], Condition::Always)
                .size([window_size.width, layout.height], Condition::Always)
                .title_bar(false)
                .draw_background(false)
                .movable(false)
                .resizable(false)
                .collapsible(false)
                .scroll_bar(false)
                .scrollable(false)
                .build(&ui, || {
                    ui.set_window_font_scale(0.8);
                    for (index, &pos) in layout.tools.iter().enumerate() {
                        let ptype = TOOLS[index].0;
                        if tool_button(&ui, index, pos, ptype == *selected_particle) {
                            *selected_particle = ptype;
                        }
                    }

                    let [x, y] = layout.controls;
                    // Brush size
                    ui.set_cursor_pos([x, y + 14.0]);
                    ui.align_text_to_frame_padding();
                    ui.text("Brush");
                    ui.same_line();
                    ui.set_next_item_width(110.0);
                    Slider::new("##brush_size", 1, 10).build(&ui, brush_size);
                    ui.same_line();
                    ui.text_disabled("- / =");
                    // Pause and empty sandbox
                    ui.set_cursor_pos([x, y + 52.0]);
                    let pause_label = if *game_paused {
                        "Resume (Space)"
                    } else {
                        "Pause (Space)"
                    };
                    if ui.button_with_size(pause_label, [96.0, 30.0]) {
                        *game_paused = !*game_paused;
                    }
                    ui.set_cursor_pos([x + 104.0, y + 52.0]);
                    if ui.button_with_size("Empty (Bksp)", [96.0, 30.0]) {
                        *empty_requested = true;
                    }
                });
        }

        // Draw the FPS counter
        if self.should_display_fps {
            let y = window_size.height - toolbar_height - 26.0;
            ImWindow::new("fps_window")
                .always_auto_resize(true)
                .position([10.0, y], Condition::Always)
                .title_bar(false)
                .draw_background(false)
                .movable(false)
                .resizable(false)
                .no_inputs()
                .build(&ui, || ui.text(format!("FPS: {:.0}", ui.io().framerate)));
        }

        // Draw the empty sandbox popup, asked for by the toolbar button or Backspace. It lives
        // outside the toolbar so that it also works while the toolbar is hidden.
        style2.clear();
        if self.empty_requested {
            self.empty_requested = false;
            if start_empty_confirmation(
                self.empty_popup_open,
                game_paused,
                &mut self.was_paused_before_popup,
            ) {
                self.empty_popup_open = true;
                ui.open_popup("empty_sandbox_popup");
            }
        }
        let was_paused_before_popup = self.was_paused_before_popup;
        let empty_popup_open = &mut self.empty_popup_open;
        ui.popup_modal("empty_sandbox_popup")
            .title_bar(false)
            .movable(false)
            .resizable(false)
            .build(&ui, || {
                ui.text("Empty Sandbox?");
                if ui.button_with_size("Yes", [60.0, 30.0]) {
                    sandbox.empty_out();
                    ui.close_current_popup();
                    *game_paused = was_paused_before_popup;
                    *empty_popup_open = false;
                }
                ui.same_line();
                if ui.button_with_size("No", [60.0, 30.0]) {
                    ui.close_current_popup();
                    *game_paused = was_paused_before_popup;
                    *empty_popup_open = false;
                }
            });

        for style in style1 {
            style.pop();
        }
        drop(style2);
        // Draw the profiler
        if self.should_display_profiler {
            self.profiler_ui.window(&ui);
        }

        // Render
        self.imgui_platform.prepare_render(&ui, window);
        let draw_data = ui.render();
        // imgui builds a slice from a null pointer when there is nothing to draw, such as on the
        // first frame, which panics in debug builds
        if draw_data.draw_lists_count() == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("ui_render_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: render_texture,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: true,
                },
            })],
            depth_stencil_attachment: None,
        });
        self.imgui_renderer
            .render(draw_data, queue, device, &mut pass)
            .expect("Failed to render UI");
    }

    pub fn handle_event(&mut self, window: &Window, event: &Event<'_, ()>) {
        self.imgui_platform
            .handle_event(self.imgui.io_mut(), window, event);
    }

    pub fn ui_wants_mouse_input(&self) -> bool {
        self.imgui.io().want_capture_mouse
    }
}

/// Start asking whether to empty the sandbox: pause the game and remember whether it was
/// paused before. Returns whether the popup should be opened; a request while it is already
/// open changes nothing, so the state from before the first request is kept.
fn start_empty_confirmation(
    popup_open: bool,
    game_paused: &mut bool,
    was_paused_before_popup: &mut bool,
) -> bool {
    if popup_open {
        return false;
    }
    *was_paused_before_popup = *game_paused;
    *game_paused = true;
    true
}

pub fn ptype_ui_color(ptype: Option<ParticleType>) -> [u8; 3] {
    match ptype {
        None => [26, 26, 26],
        Some(ParticleType::Sand) => [196, 192, 135],
        Some(ParticleType::Water) => [26, 91, 165],
        Some(ParticleType::Acid) => [148, 219, 10],
        Some(ParticleType::Iridium) => [100, 100, 100],
        Some(ParticleType::Replicator) => [78, 21, 77],
        Some(ParticleType::Plant) => [6, 89, 9],
        Some(ParticleType::Cryotheum) => [12, 193, 255],
        Some(ParticleType::Unstable) => [94, 78, 55],
        Some(ParticleType::Electricity) => [255, 244, 49],
        Some(ParticleType::Glass) => unreachable!(),
        Some(ParticleType::Life) => [135, 12, 211],
        Some(ParticleType::SuperLife) => unreachable!(),
        Some(ParticleType::Blood) => unreachable!(),
        Some(ParticleType::Smoke) => unreachable!(),
        Some(ParticleType::Fire) => [255, 151, 20],
        Some(ParticleType::Mirror) => [78, 216, 131],
        Some(ParticleType::Steam) => unreachable!(),
        Some(ParticleType::Glitch) => [89, 96, 90],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_request_pauses_and_remembers_running_game() {
        let (mut paused, mut was_paused) = (false, false);
        assert!(start_empty_confirmation(
            false,
            &mut paused,
            &mut was_paused
        ));
        assert!(paused);
        assert!(!was_paused);
    }

    #[test]
    fn empty_request_remembers_paused_game() {
        let (mut paused, mut was_paused) = (true, false);
        assert!(start_empty_confirmation(
            false,
            &mut paused,
            &mut was_paused
        ));
        assert!(paused);
        assert!(was_paused);
    }

    #[test]
    fn second_request_while_open_keeps_original_pause_state() {
        let (mut paused, mut was_paused) = (false, false);
        assert!(start_empty_confirmation(
            false,
            &mut paused,
            &mut was_paused
        ));
        assert!(!start_empty_confirmation(
            true,
            &mut paused,
            &mut was_paused
        ));
        assert!(paused);
        assert!(!was_paused);
    }
}
