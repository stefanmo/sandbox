//! Feeds winit events to imgui.
//!
//! Adapted from `imgui-winit-support` 0.8 (MIT/Apache-2.0), whose releases for winit 0.27 require
//! newer imgui and wgpu versions than `pixels` supports. winit 0.27 is needed because older
//! versions lose their connection to current Wayland compositors before showing a window.

use imgui::{BackendFlags, ConfigFlags, Context, Io, Key, MouseCursor, Ui};
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::error::ExternalError;
use winit::event::{
    DeviceEvent, ElementState, Event, KeyboardInput, MouseButton, MouseScrollDelta, TouchPhase,
    VirtualKeyCode, WindowEvent,
};
use winit::window::{CursorIcon, Window};

/// Remembers presses until the next frame, so that a press and release within one frame still
/// registers as a click.
#[derive(Clone, Copy, Default)]
struct Button {
    is_down: bool,
    pressed_this_frame: bool,
}

pub struct ImguiPlatform {
    scale_factor: f64,
    mouse_buttons: [Button; 5],
    /// The last cursor applied to the window. The inner `None` is a hidden cursor.
    cursor: Option<Option<MouseCursor>>,
}

impl ImguiPlatform {
    pub fn new(imgui: &mut Context, window: &Window) -> Self {
        let io = imgui.io_mut();
        io.backend_flags.insert(BackendFlags::HAS_MOUSE_CURSORS);
        io.backend_flags.insert(BackendFlags::HAS_SET_MOUSE_POS);
        for (key, keycode) in [
            (Key::Tab, VirtualKeyCode::Tab),
            (Key::LeftArrow, VirtualKeyCode::Left),
            (Key::RightArrow, VirtualKeyCode::Right),
            (Key::UpArrow, VirtualKeyCode::Up),
            (Key::DownArrow, VirtualKeyCode::Down),
            (Key::PageUp, VirtualKeyCode::PageUp),
            (Key::PageDown, VirtualKeyCode::PageDown),
            (Key::Home, VirtualKeyCode::Home),
            (Key::End, VirtualKeyCode::End),
            (Key::Insert, VirtualKeyCode::Insert),
            (Key::Delete, VirtualKeyCode::Delete),
            (Key::Backspace, VirtualKeyCode::Back),
            (Key::Space, VirtualKeyCode::Space),
            (Key::Enter, VirtualKeyCode::Return),
            (Key::Escape, VirtualKeyCode::Escape),
            (Key::KeyPadEnter, VirtualKeyCode::NumpadEnter),
            (Key::A, VirtualKeyCode::A),
            (Key::C, VirtualKeyCode::C),
            (Key::V, VirtualKeyCode::V),
            (Key::X, VirtualKeyCode::X),
            (Key::Y, VirtualKeyCode::Y),
            (Key::Z, VirtualKeyCode::Z),
        ] {
            io[key] = keycode as _;
        }

        let scale_factor = window.scale_factor();
        io.display_framebuffer_scale = [scale_factor as f32; 2];
        set_display_size(io, window.inner_size(), scale_factor);

        Self {
            scale_factor,
            mouse_buttons: [Button::default(); 5],
            cursor: None,
        }
    }

    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    pub fn handle_event(&mut self, io: &mut Io, window: &Window, event: &Event<'_, ()>) {
        match event {
            Event::WindowEvent { window_id, event } if *window_id == window.id() => {
                self.handle_window_event(io, window, event);
            }
            // Keys can be released while another window has focus
            Event::DeviceEvent {
                event:
                    DeviceEvent::Key(KeyboardInput {
                        state: ElementState::Released,
                        virtual_keycode: Some(key),
                        ..
                    }),
                ..
            } => io.keys_down[*key as usize] = false,
            _ => {}
        }
    }

    fn handle_window_event(&mut self, io: &mut Io, window: &Window, event: &WindowEvent) {
        match event {
            WindowEvent::Resized(size) => set_display_size(io, *size, window.scale_factor()),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if io.mouse_pos.iter().all(|position| position.is_finite()) {
                    let change = (scale_factor / self.scale_factor) as f32;
                    io.mouse_pos = io.mouse_pos.map(|position| position * change);
                }
                self.scale_factor = *scale_factor;
                io.display_framebuffer_scale = [*scale_factor as f32; 2];
                set_display_size(io, window.inner_size(), *scale_factor);
            }

            WindowEvent::ModifiersChanged(modifiers) => {
                io.key_shift = modifiers.shift();
                io.key_ctrl = modifiers.ctrl();
                io.key_alt = modifiers.alt();
                io.key_super = modifiers.logo();
            }
            WindowEvent::KeyboardInput {
                input:
                    KeyboardInput {
                        virtual_keycode: Some(key),
                        state,
                        ..
                    },
                ..
            } => {
                let is_down = *state == ElementState::Pressed;
                io.keys_down[*key as usize] = is_down;
                // ModifiersChanged is not sent reliably on every platform
                match key {
                    VirtualKeyCode::LShift | VirtualKeyCode::RShift => io.key_shift = is_down,
                    VirtualKeyCode::LControl | VirtualKeyCode::RControl => io.key_ctrl = is_down,
                    VirtualKeyCode::LAlt | VirtualKeyCode::RAlt => io.key_alt = is_down,
                    VirtualKeyCode::LWin | VirtualKeyCode::RWin => io.key_super = is_down,
                    _ => {}
                }
            }
            // '\u{7f}' is backspace, which is already handled as a key
            WindowEvent::ReceivedCharacter(character) if *character != '\u{7f}' => {
                io.add_input_character(*character);
            }

            WindowEvent::CursorMoved { position, .. } => {
                let position = position.to_logical::<f32>(window.scale_factor());
                io.mouse_pos = [position.x, position.y];
            }
            WindowEvent::MouseWheel {
                delta,
                phase: TouchPhase::Moved,
                ..
            } => match delta {
                MouseScrollDelta::LineDelta(x, y) => {
                    io.mouse_wheel_h = *x;
                    io.mouse_wheel = *y;
                }
                MouseScrollDelta::PixelDelta(delta) => {
                    io.mouse_wheel_h += scroll_direction(delta.x);
                    io.mouse_wheel += scroll_direction(delta.y);
                }
            },
            WindowEvent::MouseInput { state, button, .. } => {
                let index = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    MouseButton::Other(index) => *index as usize,
                };
                if let Some(button) = self.mouse_buttons.get_mut(index) {
                    button.is_down = *state == ElementState::Pressed;
                    button.pressed_this_frame |= button.is_down;
                }
            }

            _ => {}
        }
    }

    /// Call before `Context::frame`.
    pub fn prepare_frame(&mut self, io: &mut Io, window: &Window) -> Result<(), ExternalError> {
        for (is_down, button) in io.mouse_down.iter_mut().zip(&mut self.mouse_buttons) {
            *is_down = button.is_down || button.pressed_this_frame;
            button.pressed_this_frame = false;
        }
        if io.want_set_mouse_pos {
            let [x, y] = io.mouse_pos;
            window.set_cursor_position(LogicalPosition::new(x, y))?;
        }
        Ok(())
    }

    /// Call before `Ui::render`.
    pub fn prepare_render(&mut self, ui: &Ui<'_>, window: &Window) {
        let io = ui.io();
        if io
            .config_flags
            .contains(ConfigFlags::NO_MOUSE_CURSOR_CHANGE)
        {
            return;
        }
        let cursor = ui.mouse_cursor().filter(|_| !io.mouse_draw_cursor);
        if self.cursor != Some(cursor) {
            window.set_cursor_visible(cursor.is_some());
            if let Some(cursor) = cursor {
                window.set_cursor_icon(cursor_icon(cursor));
            }
            self.cursor = Some(cursor);
        }
    }
}

fn set_display_size(io: &mut Io, size: PhysicalSize<u32>, scale_factor: f64) {
    let size: LogicalSize<f32> = size.to_logical(scale_factor);
    io.display_size = [size.width, size.height];
}

fn scroll_direction(delta: f64) -> f32 {
    if delta > 0.0 {
        1.0
    } else if delta < 0.0 {
        -1.0
    } else {
        0.0
    }
}

fn cursor_icon(cursor: MouseCursor) -> CursorIcon {
    match cursor {
        MouseCursor::Arrow => CursorIcon::Default,
        MouseCursor::TextInput => CursorIcon::Text,
        MouseCursor::ResizeAll => CursorIcon::Move,
        MouseCursor::ResizeNS => CursorIcon::NsResize,
        MouseCursor::ResizeEW => CursorIcon::EwResize,
        MouseCursor::ResizeNESW => CursorIcon::NeswResize,
        MouseCursor::ResizeNWSE => CursorIcon::NwseResize,
        MouseCursor::Hand => CursorIcon::Hand,
        MouseCursor::NotAllowed => CursorIcon::NotAllowed,
    }
}
