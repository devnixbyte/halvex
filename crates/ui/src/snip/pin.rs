//! A pinned capture: the area stays on screen above your windows until you close it.
//!
//! It is a layer-shell surface on the top layer. Drag it to move it, right-click or use the
//! cross to close it.

use super::PinImage;
use crate::app::{App, Message};
use iced::{
    mouse,
    widget::{button, canvas, container, image, stack},
    Background, Border, Color, Element, Length, Padding, Rectangle, Renderer, Theme,
};

pub struct Pin {
    pub image: PinImage,
    /// Position on the monitor, logical pixels.
    pub x: f64,
    pub y: f64,
}

/// Moves with the cursor: the surface follows, so the cursor's place on it stays the same.
struct Mover {
    id: u32,
}

#[derive(Default)]
pub struct Grab(Option<(f64, f64)>);

impl canvas::Program<Message> for Mover {
    type State = Grab;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        let at = cursor.position_in(bounds).map(|p| (f64::from(p.x), f64::from(p.y)));
        match event {
            iced::Event::Mouse(Mouse::ButtonPressed(Button::Left)) => {
                state.0 = Some(at?);
                Some(canvas::Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(Mouse::ButtonPressed(Button::Right)) => {
                Some(canvas::Action::publish(Message::PinClose(self.id)).and_capture())
            }
            iced::Event::Mouse(Mouse::CursorMoved { .. }) => {
                let (gx, gy) = state.0?;
                let (x, y) = at?;
                let (dx, dy) = (x - gx, y - gy);
                (dx.abs() >= 1.0 || dy.abs() >= 1.0)
                    .then(|| canvas::Action::publish(Message::PinDrag(self.id, dx, dy)).and_capture())
            }
            iced::Event::Mouse(Mouse::ButtonReleased(Button::Left)) => {
                state.0 = None;
                None
            }
            _ => None,
        }
    }

    fn draw(&self, _: &Self::State, _: &Renderer, _: &Theme, _: Rectangle, _: mouse::Cursor) -> Vec<canvas::Geometry> {
        Vec::new()
    }

    fn mouse_interaction(&self, state: &Self::State, _: Rectangle, _: mouse::Cursor) -> mouse::Interaction {
        if state.0.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        }
    }
}

pub fn view(app: &App, id: u32) -> Element<'_, Message> {
    let Some(pin) = app.pins.get(&id) else { return iced::widget::space().into() };
    let close = button(app.look.icon("close", 12.0, Color::WHITE))
        .padding(5)
        .on_press(Message::PinClose(id))
        .style(|_, status| button::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.0,
                0.0,
                0.0,
                if status == button::Status::Hovered { 0.8 } else { 0.5 },
            ))),
            border: Border { radius: 11.0.into(), ..Border::default() },
            ..button::Style::default()
        });
    let accent = app.look.accent;
    // Drawn last so the picture never covers it.
    let outline = container(iced::widget::space()).width(Length::Fill).height(Length::Fill).style(move |_| container::Style {
        border: Border { color: accent, width: 2.0, radius: 2.0.into() },
        ..container::Style::default()
    });
    stack![
        image(pin.image.handle.clone()).width(Length::Fill).height(Length::Fill).content_fit(iced::ContentFit::Fill),
        canvas::Canvas::new(Mover { id }).width(Length::Fill).height(Length::Fill),
        outline,
        container(close).align_right(Length::Fill).padding(Padding::new(6.0)),
    ]
    .into()
}
