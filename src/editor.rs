use crate::notes;
use crate::{PitchToMidiParams, Shared, NO_NOTE};
use nice_plug::{context::gui::GuiContext, editor::dpi::LogicalSize, prelude::*};
use nice_plug_egui::{
    create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp, RepaintNotifier,
};
use egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use nice_plug_egui::widgets::ParamSlider;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const GREEN: Color32 = Color32::from_rgb(76, 217, 100);
const RED: Color32 = Color32::from_rgb(255, 90, 80);
const DIM: Color32 = Color32::from_gray(90);
const PANEL: Color32 = Color32::from_gray(28);
const LABEL: Color32 = Color32::from_gray(160);

/// The lowest level the meter shows.
const METER_FLOOR_DB: f32 = -80.0;

const WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(480.0, 420.0);

pub type Editor = EguiEditor<PitchToMidiEditor>;

pub fn default_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(WINDOW_SIZE, 1.0)
}

pub fn create(
    editor_state: Arc<EguiEditorState>,
    params: Arc<PitchToMidiParams>,
    shared: Arc<Shared>,
) -> Option<Editor> {
    create_egui_editor(
        editor_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_resize_hint(ResizeHint::non_resizable()),
        PitchToMidiEditor {
            params,
            shared,
            gui: None,
        },
    )
}

pub struct PitchToMidiEditor {
    params: Arc<PitchToMidiParams>,
    shared: Arc<Shared>,
    /// Only set while the window is open.
    gui: Option<GuiContext>,
}

impl NiceEguiApp for PitchToMidiEditor {
    fn build(
        &mut self,
        _ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        self.gui = Some(gui);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.as_ref() else {
            return;
        };
        let setter = &gui.param_setter();
        let (params, shared) = (&*self.params, &*self.shared);

        // The readouts follow the audio, so draw every frame.
        ui.ctx().request_repaint();
        let heard = shared.heard.load(Ordering::Relaxed);
        let sending = shared.sending.load(Ordering::Relaxed);
        let level_db = shared.level_db.load(Ordering::Relaxed);
        let frame_ms = shared.frame_seconds.load(Ordering::Relaxed) * 1000.0;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(Color32::from_gray(18))
                    .inner_margin(14.0),
            )
            .show(ui, |ui| {
                notes_display(ui, (heard >= 0.0).then_some(heard), sending);
                ui.add_space(8.0);
                level_meter(ui, level_db, params.gate.value());
                ui.add_space(12.0);
                controls(ui, setter, &params, frame_ms);
            });
    }
}

/// The note heard on the left and the note sent on the right.
fn notes_display(ui: &mut egui::Ui, heard: Option<f32>, sending: i32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 110.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, PANEL);
    let (left, right) = rect.split_left_right_at_fraction(0.5);

    painter.text(
        left.center_top() + Vec2::new(0.0, 8.0),
        Align2::CENTER_TOP,
        "Heard",
        FontId::proportional(13.0),
        LABEL,
    );
    match heard {
        Some(midi) => {
            let note = midi.round() as i32;
            painter.text(
                left.center() + Vec2::new(0.0, 6.0),
                Align2::CENTER_CENTER,
                notes::note_name(note),
                FontId::proportional(40.0),
                Color32::WHITE,
            );
            painter.text(
                left.center_bottom() - Vec2::new(0.0, 8.0),
                Align2::CENTER_BOTTOM,
                format!("{:+.0} cents", (midi - note as f32) * 100.0),
                FontId::monospace(13.0),
                LABEL,
            );
        }
        None => {
            painter.text(
                left.center() + Vec2::new(0.0, 6.0),
                Align2::CENTER_CENTER,
                "Play a note",
                FontId::proportional(18.0),
                DIM,
            );
        }
    }

    painter.line_segment(
        [
            right.left_top() + Vec2::new(0.0, 14.0),
            right.left_bottom() - Vec2::new(0.0, 14.0),
        ],
        Stroke::new(1.0_f32, Color32::from_gray(50)),
    );

    let live = sending != NO_NOTE;
    painter.text(
        right.center_top() + Vec2::new(0.0, 8.0),
        Align2::CENTER_TOP,
        "Sending",
        FontId::proportional(13.0),
        LABEL,
    );
    painter.circle_filled(
        right.right_top() + Vec2::new(-16.0, 16.0),
        5.0,
        if live { GREEN } else { Color32::from_gray(50) },
    );
    if live {
        painter.text(
            right.center() + Vec2::new(0.0, 6.0),
            Align2::CENTER_CENTER,
            notes::note_name(sending),
            FontId::proportional(40.0),
            GREEN,
        );
        painter.text(
            right.center_bottom() - Vec2::new(0.0, 8.0),
            Align2::CENTER_BOTTOM,
            format!("MIDI note {sending}"),
            FontId::monospace(13.0),
            LABEL,
        );
    } else {
        painter.text(
            right.center() + Vec2::new(0.0, 6.0),
            Align2::CENTER_CENTER,
            "-",
            FontId::proportional(40.0),
            DIM,
        );
    }
}

/// The input level, with a tick at the gate threshold.
fn level_meter(ui: &mut egui::Ui, level_db: f32, gate_db: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, PANEL);
    let x_for = |db: f32| {
        rect.left() + ((db - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0) * rect.width()
    };
    let color = if level_db > -3.0 {
        RED
    } else if level_db >= gate_db {
        Color32::from_gray(170)
    } else {
        Color32::from_gray(80)
    };
    painter.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(x_for(level_db), rect.bottom())),
        3.0,
        color,
    );
    let gate_x = x_for(gate_db);
    painter.line_segment(
        [
            Pos2::new(gate_x, rect.top() - 2.0),
            Pos2::new(gate_x, rect.bottom() + 2.0),
        ],
        Stroke::new(2.0_f32, GREEN),
    );
}

fn controls(ui: &mut egui::Ui, setter: &ParamSetter, params: &PitchToMidiParams, frame_ms: f32) {
    egui::Grid::new("controls")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            let slider = |ui: &mut egui::Ui, label: &str, param| {
                ui.colored_label(LABEL, label);
                ui.add(ParamSlider::for_param(param, setter).with_width(200.0));
                ui.end_row();
            };

            ui.colored_label(LABEL, "Range");
            ui.add(ParamSlider::for_param(&params.range, setter).with_width(200.0));
            ui.end_row();
            ui.label("");
            ui.colored_label(
                DIM,
                format!("Notes sound about {frame_ms:.0} ms after the pluck"),
            );
            ui.end_row();

            slider(ui, "Gate", &params.gate);
            int_slider(ui, setter, "Transpose", &params.transpose);
            int_slider(ui, setter, "MIDI channel", &params.channel);
            slider(ui, "Velocity sensitivity", &params.velocity_sensitivity);

            ui.colored_label(LABEL, "Notes");
            ui.horizontal(|ui| {
                checkbox(ui, setter, &params.retrigger, "Retrigger on re-pluck");
                checkbox(ui, setter, &params.mute, "Mute guitar");
            });
            ui.end_row();

            ui.colored_label(LABEL, "Pitch bend");
            ui.horizontal(|ui| {
                checkbox(ui, setter, &params.pitch_bend, "Send");
                ui.add_enabled_ui(params.pitch_bend.value(), |ui| {
                    ui.add(ParamSlider::for_param(&params.bend_range, setter).with_width(130.0));
                });
            });
            ui.end_row();
        });
}

fn int_slider(ui: &mut egui::Ui, setter: &ParamSetter, label: &str, param: &IntParam) {
    ui.colored_label(LABEL, label);
    ui.add(ParamSlider::for_param(param, setter).with_width(200.0));
    ui.end_row();
}

fn checkbox(ui: &mut egui::Ui, setter: &ParamSetter, param: &BoolParam, label: &str) {
    let mut value = param.value();
    if ui.checkbox(&mut value, label).changed() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, value);
        setter.end_set_parameter(param);
    }
}
