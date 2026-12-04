use std::{sync::RwLock, time::Duration};

use eframe::egui::{
    self, Button, Color32, Context, FontId, Frame, Id, Key, Layout, RichText, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, ViewportBuilder, ViewportCommand,
};
use tokio::sync::{mpsc, oneshot};

use crate::{
    agent::{AuthInfo, ResponderMap, UiRequest, UiResponse},
    config::{Config, Palette, Placement, SystemAppearance},
};

pub struct App<'a> {
    requests: &'a mut mpsc::UnboundedReceiver<UiRequest>,
    next: &'a mut Option<AuthInfo>,
    responses: &'a ResponderMap,
    shared_config: &'a RwLock<Config>,
    config: Config,
    system_appearance: SystemAppearance,
    viewport: ViewportBuilder,
    dialog: Option<Dialog>,
}

struct Dialog {
    info: AuthInfo,
    prompt: Option<String>,
    echo_on: bool,
    password: String,
    notice: Option<String>,
    notice_is_error: bool,
    busy: bool,
    attempt: usize,
    responder: Option<oneshot::Sender<UiResponse>>,
}

fn password_id() -> Id {
    Id::unique("eguard-password")
}

fn take_responder(responses: &ResponderMap, cookie: &str) -> Option<oneshot::Sender<UiResponse>> {
    responses.lock().ok()?.remove(cookie)
}

pub fn cancel_pending(responses: &ResponderMap, cookie: &str) {
    if let Some(responder) = take_responder(responses, cookie) {
        let _ = responder.send(UiResponse::Cancel);
    }
}

impl<'a> App<'a> {
    pub fn new(
        info: AuthInfo,
        requests: &'a mut mpsc::UnboundedReceiver<UiRequest>,
        next: &'a mut Option<AuthInfo>,
        responses: &'a ResponderMap,
        shared_config: &'a RwLock<Config>,
        config: Config,
        viewport: ViewportBuilder,
    ) -> Self {
        Self {
            requests,
            next,
            responses,
            shared_config,
            config,
            system_appearance: SystemAppearance::read(),
            viewport,
            dialog: Some(Dialog {
                info,
                prompt: None,
                echo_on: false,
                password: String::new(),
                notice: None,
                notice_is_error: false,
                busy: false,
                attempt: 1,
                responder: None,
            }),
        }
    }

    fn cancel(&mut self) {
        if let Some(dialog) = self.dialog.take()
            && let Some(responder) = dialog.responder
        {
            let _ = responder.send(UiResponse::Cancel);
        }
    }

    fn handle_request(&mut self, ctx: &Context, request: UiRequest) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };

        match request {
            UiRequest::Begin { info } => {
                *self.next = Some(info);
                self.cancel();
            }
            UiRequest::Prompt {
                info,
                prompt,
                echo_on,
                notice,
                notice_is_error,
            } => {
                if info.cookie != dialog.info.cookie {
                    cancel_pending(self.responses, &info.cookie);
                    return;
                }
                let Some(responder) = take_responder(self.responses, &info.cookie) else {
                    return;
                };

                dialog.prompt = Some(prompt);
                dialog.echo_on = echo_on;
                dialog.password.clear();
                dialog.notice = notice;
                dialog.notice_is_error = notice_is_error;
                dialog.busy = false;
                dialog.responder = Some(responder);
                if notice_is_error {
                    dialog.attempt = dialog.attempt.saturating_add(1);
                }

                TextEdit::store_state(ctx, password_id(), Default::default());
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                if self.config.behavior.autofocus {
                    ctx.memory_mut(|memory| memory.request_focus(password_id()));
                }
            }
            UiRequest::Notice {
                cookie,
                notice,
                is_error,
            } if cookie == dialog.info.cookie => {
                dialog.notice = Some(notice);
                dialog.notice_is_error = is_error;
            }
            UiRequest::Close {
                cookie,
                success,
                error,
            } if cookie == dialog.info.cookie => {
                self.dialog = None;
                if !success && let Some(error) = error {
                    eprintln!("eguard: {error}");
                }
            }
            _ => {}
        }
    }

    fn refresh_config(&mut self, ctx: &Context) {
        let config = self.shared_config.read().unwrap();
        let previous = &self.config.window;
        let current = &config.window;
        if previous != current || self.config.text.window_title != config.text.window_title {
            let viewport = current.viewport(&config.text.window_title);
            let (commands, _) = self.viewport.patch(viewport);
            for command in commands {
                ctx.send_viewport_cmd(command);
            }
            if previous.closeable != current.closeable
                || previous.minimizable != current.minimizable
            {
                ctx.send_viewport_cmd(ViewportCommand::EnableButtons {
                    close: current.closeable,
                    minimized: current.minimizable,
                    maximize: true,
                });
            }
            if previous.placement != current.placement
                && current.placement == Placement::Center
                && let Some(command) = ViewportCommand::center_on_screen(ctx)
            {
                ctx.send_viewport_cmd(command);
            }
            // Leaving fixed placement should allow the same coordinates to be reapplied later.
            if current.placement != Placement::Fixed {
                self.viewport.position = None;
            }
        }
        self.config = config.clone();
    }
}

impl Drop for App<'_> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl eframe::App for App<'_> {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.refresh_config(ctx);
        if ctx.input(|input| {
            input.viewport().close_requested()
                || (self.config.behavior.close_on_escape && input.key_pressed(Key::Escape))
        }) {
            self.cancel();
        }

        while self.dialog.is_some() {
            match self.requests.try_recv() {
                Ok(request) => self.handle_request(ctx, request),
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => self.cancel(),
            }
        }

        if self.dialog.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };

        let config = &self.config;
        let palette = config.appearance.theme(self.system_appearance);
        let mut action = DialogAction::None;
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ui, |ui| {
                let bounds = ui.max_rect();
                let padding = config.typography.padding.max(0.0);
                let card = bounds.shrink(padding.min(bounds.size().min_elem() * 0.5));
                let border = palette.background.lerp_to_gamma(palette.text, 0.25);
                let shadow = egui::epaint::Shadow {
                    offset: [0, 3],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(65),
                };
                ui.painter().add(shadow.as_shape(card, 14));
                ui.painter().rect(
                    card,
                    14,
                    palette.background,
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );

                let content = card.shrink(16.0_f32.min(card.size().min_elem() * 0.5));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
                child.set_clip_rect(content.intersect(ui.clip_rect()));
                child.spacing_mut().item_spacing = Vec2::splat(config.typography.spacing.max(0.0));
                action = dialog.show(&mut child, config, palette, border);
            });

        match action {
            DialogAction::None => {}
            DialogAction::Cancel => self.cancel(),
            DialogAction::Submit => {
                if !dialog.submit() {
                    self.dialog = None;
                }
            }
        }
        if self.dialog.is_none() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

enum DialogAction {
    None,
    Cancel,
    Submit,
}

impl Dialog {
    fn can_submit(&self) -> bool {
        !self.busy && self.responder.is_some() && !self.password.is_empty()
    }

    fn submit(&mut self) -> bool {
        let Some(responder) = self.responder.take() else {
            return false;
        };

        self.busy = true;
        self.notice = None;
        self.notice_is_error = false;
        responder
            .send(UiResponse::Password(std::mem::take(&mut self.password)))
            .is_ok()
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        config: &Config,
        palette: Palette,
        border: Color32,
    ) -> DialogAction {
        let typography = &config.typography;
        let text = &config.text;
        let font = |size| FontId::new(size, typography.font());
        let label = |value: &str, size| RichText::new(value).font(font(size)).color(palette.text);
        let small = typography.small_size;
        let body = typography.body_size;

        ui.horizontal(|ui| {
            ui.label(label("org.freedesktop.PolicyKit1", small));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(label("●", small).color(palette.success));
            });
        });
        ui.separator();
        ui.label(label(&text.title, typography.title_size));
        ui.label(label(&self.info.message, body));

        if config.behavior.show_action_id && !self.info.action_id.is_empty() {
            ui.label(label(
                &format!("{}: {}", text.action, self.info.action_id),
                small,
            ));
        }
        if config.behavior.show_details && !self.info.details.is_empty() {
            ui.label(label(&text.details, small));
            for (key, value) in &self.info.details {
                ui.add(egui::Label::new(label(&format!("{key}: {value}"), small)).wrap());
            }
        }

        let mut enter = false;
        if let Some(prompt) = &self.prompt {
            ui.label(label(prompt, small));
            let submit_on_enter = config.behavior.submit_on_enter;
            let response = ui
                .scope(|ui| {
                    let visuals = ui.visuals_mut();
                    visuals.override_text_color = Some(palette.text);
                    visuals.selection.bg_fill = palette.primary;
                    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, border);
                    visuals.widgets.active.bg_stroke = Stroke::new(1.0, palette.primary);
                    let edit = TextEdit::singleline(&mut self.password)
                        .id(password_id())
                        .hint_text(label(&text.password, typography.input_size))
                        .font(font(typography.input_size))
                        .background_color(palette.background.lerp_to_gamma(palette.text, 0.06))
                        .password(!self.echo_on)
                        .interactive(!self.busy)
                        .desired_width(f32::INFINITY)
                        .margin(typography.input_padding.max(0.0).round() as i8)
                        .return_key(None);
                    ui.add_enabled(!self.busy, edit)
                })
                .inner;
            enter = submit_on_enter
                && response.has_focus()
                && ui.input(|input| input.key_pressed(Key::Enter));
        } else {
            ui.label(label(&text.waiting, body));
        }

        if let Some(notice) = &self.notice {
            let color = if self.notice_is_error {
                palette.danger
            } else {
                palette.text
            };
            ui.label(label(notice, small).color(color));
        } else if self.busy {
            ui.label(label(&text.authenticating, small));
        }

        let can_submit = self.can_submit();
        let mut action = DialogAction::None;
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().button_padding = Vec2::new(
                typography.button_padding_x.max(0.0),
                typography.button_padding_y.max(0.0),
            );
            let [r, g, b, _] = palette.primary.to_srgba_unmultiplied();
            let luminance = 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b);
            let primary_text = if luminance >= 150_000 {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            let submit = Button::new(label(&text.submit, body).color(primary_text))
                .fill(palette.primary)
                .corner_radius(9);
            let cancel = Button::new(label(&text.cancel, body))
                .fill(palette.background)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(9);
            let submit_clicked = ui.add_enabled(can_submit, submit).clicked();
            if ui.add(cancel).clicked() {
                action = DialogAction::Cancel;
            } else if can_submit && (submit_clicked || enter) {
                action = DialogAction::Submit;
            }
        });

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(label(
                &format!("{}: {}", text.identity, self.info.user_name),
                small,
            ));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(label(
                    &format!(
                        "attempt {} of {}",
                        self.attempt,
                        config.behavior.max_attempts()
                    ),
                    small,
                ));
            });
        });

        if matches!(action, DialogAction::Submit | DialogAction::Cancel) {
            TextEdit::store_state(ui.ctx(), password_id(), Default::default());
        }
        action
    }
}
