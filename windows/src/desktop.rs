use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Button, Color32, Context, CornerRadius, Frame as Panel, Layout, Margin, RichText,
    Sense, Stroke, TextEdit, pos2, vec2,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use octopus_client::{App, Completion, Control, Fields, Frame, Language, Screen};
use octopus_protocol::{Overview, Status};

const CHROME: Color32 = Color32::from_rgb(237, 237, 237);
const SIDEBAR: Color32 = Color32::from_rgb(248, 248, 248);
const SURFACE: Color32 = Color32::from_rgb(253, 253, 253);
const INK: Color32 = Color32::from_rgb(27, 30, 33);
const MUTED: Color32 = Color32::from_rgb(101, 105, 109);
const BORDER: Color32 = Color32::from_rgb(226, 226, 227);
const ACTIVE: Color32 = Color32::from_rgb(231, 231, 233);
const ERROR: Color32 = Color32::from_rgb(159, 40, 48);
const REFRESH: Duration = Duration::from_secs(3);
const LOGO: &[u8] = include_bytes!("../../client/assets/octopus-glyph.png");

pub fn open() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1260.0, 785.0])
        .with_min_inner_size([830.0, 540.0]);
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/octopus-icon.png"))
    {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Octopus",
        options,
        Box::new(|context| Ok(Box::new(Desktop::new(&context.egui_ctx)))),
    )
}

struct Desktop {
    app: App,
    frame: Frame,
    language: Language,
    language_setting: &'static str,
    fields: Fields,
    tx: Sender<Completion>,
    rx: Receiver<Completion>,
    next_poll: Instant,
    in_flight: Option<bool>,
    deferred: Option<String>,
    sidebar: bool,
    logo: Option<egui::TextureHandle>,
    home_scene: Option<egui::TextureHandle>,
}

impl Desktop {
    fn new(ctx: &Context) -> Self {
        set_style(ctx);
        let mut app = App::default();
        let language_setting = language_path().and_then(|path| std::fs::read_to_string(path).ok());
        let language_setting = match language_setting.as_deref().map(str::trim) {
            Some("en") => "en",
            Some("zh-CN") => "zh-CN",
            _ => "system",
        };
        let language = resolve_language(language_setting);
        app.set_language(language);
        let frame = app.frame();
        let (tx, rx) = channel();
        let load_image = |name, bytes: &[u8]| {
            eframe::icon_data::from_png_bytes(bytes).ok().map(|image| {
                ctx.load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied(
                        [image.width as usize, image.height as usize],
                        &image.rgba,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            })
        };
        Self {
            app,
            frame,
            language,
            language_setting,
            fields: Fields::new(),
            tx,
            rx,
            next_poll: Instant::now(),
            in_flight: None,
            deferred: None,
            sidebar: true,
            logo: load_image("Octopus mark", LOGO),
            home_scene: load_image(
                "Home ambient field",
                include_bytes!("../../client/assets/home-ambient.png"),
            ),
        }
    }

    fn dispatch(&mut self, ctx: &Context, event: &str) {
        if self.in_flight.is_some() {
            if event != "poll" && self.in_flight == Some(true) {
                self.deferred = Some(event.into());
            }
            return;
        }
        let mut result = self.app.operation(event, self.fields.clone());
        if event == "open:Tasks" || event.starts_with("project:") {
            result = self.app.operation("new_task", Fields::new());
        }
        if let Some(frame) = result.frame {
            self.fields = frame_fields(&frame);
            self.frame = frame;
        }
        if let Some(request) = self.app.take_request() {
            self.in_flight = Some(event == "poll");
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(request.run());
                ctx.request_repaint();
            });
        }
    }

    fn process_replies(&mut self, ctx: &Context) {
        if let Ok(completion) = self.rx.try_recv() {
            let preserve = self.in_flight.take() == Some(true);
            self.next_poll = Instant::now() + REFRESH;
            if self.app.finish(completion) {
                self.frame = self.app.frame();
                if !preserve {
                    self.fields = frame_fields(&self.frame);
                }
            }
            if let Some(event) = self.deferred.take() {
                self.dispatch(ctx, &event);
            }
        }
    }
}

impl eframe::App for Desktop {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        CHROME.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.process_replies(ctx);
        let mut event = None;
        let language = self.language;
        let mut setting = self.language_setting;
        let screen = self.app.screen();
        let workspace = self.app.workspace();
        let active_tasks = matches!(
            screen,
            Screen::Tasks(_)
                | Screen::Task(_)
                | Screen::Projects
                | Screen::Agents
                | Screen::NewProject
                | Screen::NewAgent
                | Screen::NewTask(_)
        );
        egui::TopBottomPanel::top("title")
            .frame(
                Panel::NONE
                    .fill(CHROME)
                    .inner_margin(Margin::symmetric(11, 4)),
            )
            .exact_height(35.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if self.frame.navigation {
                        if icon_button(ui, Icon::Back, false, language.text("Back")).clicked() {
                            event = Some("back".into());
                        }
                        if active_tasks
                            && icon_button(
                                ui,
                                Icon::Sidebar,
                                self.sidebar,
                                language.text("Toggle task sidebar"),
                            )
                            .clicked()
                        {
                            self.sidebar = !self.sidebar;
                        }
                        ui.separator();
                    }
                    ui.label(RichText::new(&self.frame.heading).size(15.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if matches!(screen, Screen::Home)
                            && let Some(Control::Button {
                                label,
                                event: action,
                                enabled,
                            }) = &self.frame.action
                            && ui.add_enabled(*enabled, Button::new(label)).clicked()
                        {
                            event = Some(action.clone());
                        }
                        let options = [
                            ("system", language.text("System language")),
                            ("en", "English"),
                            ("zh-CN", "简体中文"),
                        ];
                        let label = options.iter().find(|(key, _)| *key == setting).unwrap().1;
                        egui::ComboBox::from_id_salt("language")
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                for (key, label) in options {
                                    ui.selectable_value(&mut setting, key, label);
                                }
                            })
                            .response
                            .on_hover_text(language.text("Language"));
                    });
                });
            });

        if self.frame.navigation {
            egui::SidePanel::left("navigation")
                .frame(
                    Panel::NONE
                        .fill(CHROME)
                        .inner_margin(Margin::symmetric(7, 9)),
                )
                .exact_width(36.0)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 7.0;
                    for (icon, label, selected) in [
                        (Icon::Home, "Home", matches!(screen, Screen::Home)),
                        (Icon::Tasks, "Tasks", active_tasks),
                        (
                            Icon::Applications,
                            "Applications",
                            matches!(screen, Screen::Applications),
                        ),
                        (Icon::Plugins, "Plugins", matches!(screen, Screen::Plugins)),
                        (Icon::Drivers, "Drivers", matches!(screen, Screen::Drivers)),
                        (
                            Icon::Settings,
                            "Settings",
                            matches!(screen, Screen::Settings),
                        ),
                    ] {
                        if icon_button(ui, icon, selected, language.text(label)).clicked() {
                            event = Some(format!("open:{label}"));
                        }
                    }
                    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                        if icon_button(ui, Icon::Disconnect, false, language.text("Disconnect"))
                            .clicked()
                        {
                            event = Some("disconnect".into());
                        }
                    });
                });

            if active_tasks && self.sidebar {
                if let Some(workspace) = workspace {
                    egui::SidePanel::left("task-sidebar")
                        .frame(
                            Panel::NONE
                                .fill(SIDEBAR)
                                .corner_radius(12)
                                .inner_margin(Margin::symmetric(11, 10)),
                        )
                        .default_width(215.0)
                        .width_range(175.0..=300.0)
                        .show(ctx, |ui| {
                            draw_sidebar(ui, workspace, screen, language, &mut event)
                        });
                }
            }
        }

        egui::CentralPanel::default()
            .frame(
                Panel::NONE
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(13)
                    .outer_margin(Margin {
                        left: 3,
                        right: 8,
                        top: 0,
                        bottom: 7,
                    })
                    .inner_margin(19),
            )
            .show(ctx, |ui| {
                if matches!(screen, Screen::Home)
                    && let Some(scene) = &self.home_scene
                {
                    ui.painter().image(
                        scene.id(),
                        ui.max_rect(),
                        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                if !self.frame.error.is_empty() {
                    ui.colored_label(ERROR, &self.frame.error);
                    ui.add_space(8.0);
                }
                draw_content(
                    ui,
                    &self.frame,
                    screen,
                    &mut self.fields,
                    self.logo.as_ref(),
                    language,
                    &mut event,
                );
            });

        if setting != self.language_setting {
            self.language_setting = setting;
            self.language = resolve_language(setting);
            self.app.set_language(self.language);
            self.frame = self.app.frame();
            if let Some(path) = language_path()
                && let Some(directory) = path.parent()
                && std::fs::create_dir_all(directory).is_ok()
            {
                let _ = std::fs::write(path, setting);
            }
            ctx.request_repaint();
        }
        if let Some(event) = event {
            self.dispatch(ctx, &event);
        } else if self.frame.navigation && self.in_flight.is_none() {
            if Instant::now() >= self.next_poll {
                self.dispatch(ctx, "poll");
            }
            ctx.request_repaint_after(
                self.next_poll
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(20)),
            );
        }
    }
}

fn language_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("Octopus").join("language"))
}

fn resolve_language(setting: &str) -> Language {
    if setting == "system" {
        sys_locale::get_locale()
            .as_deref()
            .map_or(Language::English, Language::from_tag)
    } else {
        Language::from_tag(setting)
    }
}

fn frame_fields(frame: &Frame) -> Fields {
    frame
        .body
        .iter()
        .chain(frame.composer.iter().flatten())
        .filter_map(|control| match control {
            Control::Input { id, text, .. } => Some((id.clone(), text.clone())),
            Control::Choice { id, value, .. } => Some((id.clone(), value.clone())),
            Control::Check { id, checked, .. } => Some((id.clone(), checked.to_string())),
            _ => None,
        })
        .collect()
}

fn draw_sidebar(
    ui: &mut egui::Ui,
    workspace: &Overview,
    screen: &Screen,
    language: Language,
    event: &mut Option<String>,
) {
    let project_filter = match screen {
        Screen::Tasks(project) | Screen::NewTask(project) => project.as_deref(),
        _ => None,
    };
    if ui
        .add(
            Button::new(language.text("All tasks"))
                .fill(ACTIVE)
                .corner_radius(12),
        )
        .clicked()
    {
        *event = Some("open:Tasks".into());
    }
    ui.add_space(13.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            section(
                ui,
                language.text("Projects"),
                language.text("Add Project"),
                "new_project",
                event,
            );
            for project in &workspace.projects {
                if sidebar_row(
                    ui,
                    Icon::Project,
                    &project.name,
                    project_filter == Some(&project.id),
                    None,
                ) {
                    *event = Some(format!("project:{}", project.id));
                }
            }

            ui.add_space(14.0);
            section(
                ui,
                language.text("Agents"),
                language.text("Add Agent"),
                "new_agent",
                event,
            );
            for agent in &workspace.agents {
                if sidebar_row(
                    ui,
                    Icon::Agent,
                    &agent.name,
                    matches!(screen, Screen::Agents),
                    None,
                ) {
                    *event = Some("open:Agents".into());
                }
            }

            ui.add_space(14.0);
            section(
                ui,
                language.text("Tasks"),
                language.text("Add Task"),
                "new_task",
                event,
            );
            for task in workspace.tasks.iter().filter(|task| {
                task.id != "home" && project_filter.is_none_or(|project| project == task.project_id)
            }) {
                let status = match task.status {
                    Status::Failed => Some(("!", ERROR)),
                    Status::Running => Some(("•", INK)),
                    Status::Queued => Some(("•", MUTED)),
                    _ => None,
                };
                let selected = matches!(screen, Screen::Task(id) if *id == task.id);
                if sidebar_row(ui, Icon::Tasks, &task.title, selected, status) {
                    *event = Some(format!("task:{}", task.id));
                }
            }
        });
}

fn section(ui: &mut egui::Ui, label: &str, add_label: &str, add: &str, event: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(MUTED).size(13.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Add, false, add_label).clicked() {
                *event = Some(add.into());
            }
        });
    });
}

fn sidebar_row(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    status: Option<(&str, Color32)>,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let painter = ui.painter_at(rect);
    if selected || response.hovered() {
        painter.rect_filled(rect, 8, ACTIVE);
    }
    paint_icon(
        &painter,
        icon,
        pos2(rect.left() + 12.0, rect.center().y),
        INK,
        0.80,
    );
    let right = if status.is_some() { 19.0 } else { 5.0 };
    let text_region = egui::Rect::from_min_max(
        pos2(rect.left() + 27.0, rect.top()),
        pos2(rect.right() - right, rect.bottom()),
    );
    let text = painter.layout_no_wrap(label.into(), egui::FontId::proportional(13.5), INK);
    painter.with_clip_rect(text_region).galley(
        pos2(text_region.left(), rect.center().y - text.size().y / 2.0),
        text,
        INK,
    );
    if let Some((symbol, color)) = status {
        painter.text(
            pos2(rect.right() - 7.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            symbol,
            egui::FontId::proportional(14.0),
            color,
        );
    }
    response.on_hover_text(label).clicked()
}

fn set_style(ctx: &Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = CHROME;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::WHITE;
    visuals.override_text_color = Some(INK);
    visuals.selection.bg_fill = Color32::from_rgb(208, 224, 244);
    visuals.widgets.inactive.bg_fill = ACTIVE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_gray(196));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(220, 221, 224);
    ctx.set_visuals(visuals);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(8.0, 7.0);
    ctx.set_style(style);

    let mut fonts = egui::FontDefinitions::default();
    if let Some(root) = std::env::var_os("WINDIR") {
        let path = PathBuf::from(root).join("Fonts");
        for name in [
            "segoeui.ttf",
            "msyh.ttc",
            "simhei.ttf",
            "simsun.ttc",
            "Deng.ttf",
        ] {
            if let Ok(bytes) = std::fs::read(path.join(name)) {
                fonts
                    .font_data
                    .insert(name.into(), egui::FontData::from_owned(bytes).into());
                let proportional = fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default();
                if name == "segoeui.ttf" {
                    proportional.insert(0, name.into());
                } else {
                    proportional.push(name.into());
                    fonts
                        .families
                        .entry(egui::FontFamily::Monospace)
                        .or_default()
                        .push(name.into());
                    break;
                }
            }
        }
    }
    const CHINESE_FONT: &str = "Noto Sans CJK SC";
    fonts.font_data.insert(
        CHINESE_FONT.into(),
        egui::FontData::from_static(include_bytes!("../assets/NotoSansCJKsc-common.otf")).into(),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push(CHINESE_FONT.into());
    }
    ctx.set_fonts(fonts);
}

fn draw_content(
    ui: &mut egui::Ui,
    frame: &Frame,
    screen: &Screen,
    fields: &mut Fields,
    logo: Option<&egui::TextureHandle>,
    language: Language,
    event: &mut Option<String>,
) {
    let messages = frame
        .body
        .iter()
        .any(|control| matches!(control, Control::Message { .. }));
    if matches!(screen, Screen::Home)
        && let Some(composer) = &frame.composer
    {
        ui.add_space((ui.available_height() * 0.06).clamp(12.0, 54.0));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(&frame.heading).size(26.0));
            if let Some(provider) = &frame.home_provider {
                Panel::NONE
                    .fill(SIDEBAR)
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(10, 3))
                    .show(ui, |ui| {
                        ui.label(RichText::new(provider).size(12.0).color(MUTED))
                    });
            }
        });
        ui.add_space(12.0);
        let stage_height = ui.available_height();
        centered_width(ui, 620.0, |ui| {
            if frame.welcome_mark {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), (stage_height - 116.0).max(1.0)),
                    Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.vertical_centered(|ui| welcome(ui, logo, note_text(frame)));
                    },
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("home-response", frame.home_message_id))
                    .max_height((stage_height - 116.0).max(1.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if frame.compact_reply {
                            ui.add_space(((stage_height - 176.0) / 2.0).max(0.0));
                        }
                        for item in &frame.body {
                            draw_control(ui, item, fields, language, event);
                        }
                    });
            }
            ui.add_space(8.0);
            draw_composer(ui, composer, fields, language, event);
        });
        return;
    }
    if let Some(composer) = &frame.composer {
        if messages
            || frame
                .body
                .iter()
                .any(|item| matches!(item, Control::Note { quiet: true, .. }))
        {
            egui::ScrollArea::vertical()
                .id_salt(("transcript", screen.task_id()))
                .stick_to_bottom(frame.tail)
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 117.0).max(80.0))
                .show(ui, |ui| {
                    centered_width(ui, 690.0, |ui| {
                        for item in &frame.body {
                            draw_control(ui, item, fields, language, event);
                        }
                    });
                });
            ui.add_space(8.0);
            centered_width(ui, 690.0, |ui| {
                draw_composer(ui, composer, fields, language, event)
            });
        } else {
            ui.add_space((ui.available_height() * 0.33 - 55.0).max(10.0));
            welcome(ui, logo, note_text(frame));
            centered_width(ui, 540.0, |ui| {
                draw_composer(ui, composer, fields, language, event)
            });
        }
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("content")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if matches!(screen, Screen::Connect | Screen::NewTask(_)) {
                ui.add_space((ui.available_height().min(600.0) * 0.20).max(12.0));
                welcome(ui, logo, note_text(frame));
            } else {
                ui.add_space(19.0);
            }
            centered_width(ui, 540.0, |ui| {
                for item in frame.body.iter().skip(usize::from(frame.welcome_mark)) {
                    draw_control(ui, item, fields, language, event);
                }
            });
        });
}

fn note_text(frame: &Frame) -> &str {
    match frame.body.first() {
        Some(Control::Note { text, .. }) => text,
        _ => &frame.heading,
    }
}

fn centered_width(ui: &mut egui::Ui, max_width: f32, draw: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width().min(max_width);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space((ui.available_width() - width) / 2.0);
        ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), draw);
    });
}

fn welcome(ui: &mut egui::Ui, logo: Option<&egui::TextureHandle>, title: &str) {
    ui.vertical_centered(|ui| {
        if let Some(logo) = logo {
            ui.add(
                egui::Image::new((logo.id(), vec2(45.0, 45.0))).tint(Color32::from_white_alpha(45)),
            );
            ui.add_space(14.0);
        }
        ui.label(RichText::new(title).size(23.0).strong());
    });
    ui.add_space(22.0);
}

fn draw_composer(
    ui: &mut egui::Ui,
    composer: &[Control],
    fields: &mut Fields,
    language: Language,
    event: &mut Option<String>,
) {
    Panel::NONE
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(16)
        .inner_margin(12)
        .show(ui, |ui| {
            let message_id = ui.id().with("message");
            for item in composer {
                if matches!(item, Control::Input { .. }) {
                    draw_control(ui, item, fields, language, event);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for item in composer {
                    if let Control::Button {
                        label,
                        event: action,
                        enabled,
                    } = item
                    {
                        let ready = *enabled
                            && fields
                                .get("message")
                                .is_some_and(|text| !text.trim().is_empty());
                        let caption = if *enabled { "" } else { label };
                        let button =
                            Button::new(RichText::new(caption).size(21.0).color(Color32::WHITE))
                                .corner_radius(18)
                                .fill(if ready { INK } else { MUTED })
                                .min_size(vec2(33.0, 33.0));
                        let response = ui
                            .add_enabled(ready, button)
                            .on_hover_text(language.text("Send message (Ctrl+Enter)"));
                        if *enabled {
                            paint_icon(
                                ui.painter(),
                                Icon::Send,
                                response.rect.center(),
                                Color32::WHITE,
                                1.0,
                            );
                        }
                        let shortcut = ready
                            && ui.memory(|memory| memory.has_focus(message_id))
                            && ui.input_mut(|input| {
                                input.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
                            });
                        if response.clicked() || shortcut {
                            *event = Some(action.clone());
                        }
                    }
                }
            });
        });
}

fn draw_control(
    ui: &mut egui::Ui,
    item: &Control,
    fields: &mut Fields,
    language: Language,
    event: &mut Option<String>,
) {
    match item {
        Control::Section { label, action, .. } => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).color(MUTED));
                draw_control(ui, action, fields, language, event);
            });
        }
        Control::Note { text, quiet } => {
            let text = if *quiet {
                RichText::new(text).size(13.0).color(MUTED)
            } else {
                RichText::new(text).size(17.0).strong()
            };
            ui.label(text);
        }
        Control::Button {
            label,
            event: action,
            enabled,
        } => {
            let primary = action == "connect" || action.starts_with("save_");
            let mut button =
                Button::new(RichText::new(label).color(if primary { Color32::WHITE } else { INK }))
                    .corner_radius(8)
                    .min_size(vec2(76.0, 30.0));
            if primary {
                button = button.fill(INK);
            }
            if ui.add_enabled(*enabled, button).clicked() {
                *event = Some(action.clone());
            }
        }
        Control::Input {
            id,
            hint,
            text,
            mode,
        } => {
            let edit_id = ui.id().with(id);
            let width = ui.available_width();
            let value = fields.entry(id.clone()).or_insert_with(|| text.clone());
            if mode == "multiline" {
                ui.add(
                    TextEdit::multiline(value)
                        .id(edit_id)
                        .hint_text(hint)
                        .desired_width(width)
                        .desired_rows(if id == "message" { 2 } else { 4 })
                        .frame(id != "message"),
                );
            } else {
                ui.label(RichText::new(hint).color(MUTED));
                ui.add(
                    TextEdit::singleline(value)
                        .id(edit_id)
                        .password(mode == "password")
                        .desired_width(width),
                );
            }
        }
        Control::Choice {
            id,
            caption,
            value,
            choices,
        } => {
            let selected = fields.entry(id.clone()).or_insert_with(|| value.clone());
            let label = choices
                .iter()
                .find(|choice| choice.key == *selected)
                .map(|choice| choice.label.as_str())
                .unwrap_or(language.text("Select…"));
            ui.horizontal(|ui| {
                ui.label(RichText::new(caption).color(MUTED));
                egui::ComboBox::from_id_salt(id)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for choice in choices {
                            ui.selectable_value(selected, choice.key.clone(), &choice.label);
                        }
                    });
            });
        }
        Control::Check { id, label, checked } => {
            let value = fields
                .entry(id.clone())
                .or_insert_with(|| checked.to_string());
            let mut checked = *value == "true";
            if ui.checkbox(&mut checked, label).changed() {
                *value = checked.to_string();
            }
        }
        Control::BrowserLink { label, url } => {
            ui.hyperlink_to(label, url);
        }
        Control::Copy { label, value } => {
            if ui.button(label).clicked() {
                ui.ctx().copy_text(value.clone());
            }
        }
        Control::Message {
            speaker,
            text,
            style,
        } => {
            if style == "user" {
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    Panel::NONE
                        .fill(CHROME)
                        .corner_radius(13)
                        .inner_margin(11)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(ui.available_width().min(480.0));
                                ui.add(egui::Label::new(text).wrap().selectable(true));
                            });
                        });
                });
            } else if style == "assistant" {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    CommonMarkViewer::new().show(ui, &mut CommonMarkCache::default(), text);
                });
                ui.output_mut(|output| {
                    output.commands.retain(|command| match command {
                        egui::OutputCommand::OpenUrl(link) => {
                            link.url.starts_with("https://") || link.url.starts_with("http://")
                        }
                        _ => true,
                    })
                });
            } else {
                let text_color = if style == "error" { ERROR } else { INK };
                ui.label(RichText::new(speaker).color(MUTED).size(12.0));
                let mut body = RichText::new(text).color(text_color).size(15.0);
                if style == "tool" {
                    body = body.monospace();
                }
                ui.add(egui::Label::new(body).wrap().selectable(true));
            }
            ui.add_space(12.0);
        }
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Back,
    Sidebar,
    Home,
    Tasks,
    Applications,
    Drivers,
    Plugins,
    Settings,
    Disconnect,
    Add,
    Send,
    Project,
    Agent,
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, selected: bool, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(35.0, 35.0), Sense::click());
    let painter = ui.painter_at(rect);
    if selected || response.hovered() {
        painter.rect_filled(rect, 9, ACTIVE);
    }
    paint_icon(
        &painter,
        icon,
        rect.center(),
        if selected { INK } else { MUTED },
        1.0,
    );
    response.on_hover_text(label)
}

fn paint_icon(painter: &egui::Painter, icon: Icon, center: egui::Pos2, color: Color32, scale: f32) {
    let pt = |x: f32, y: f32| center + vec2(x, y) * scale;
    let line = |path: &[[f32; 2]]| {
        painter.add(egui::Shape::line(
            path.iter().map(|[x, y]| pt(*x, *y)).collect(),
            Stroke::new(1.45_f32, color),
        ));
    };
    let box_ = |x: f32, y: f32, w: f32, h: f32| {
        painter.rect_stroke(
            egui::Rect::from_min_size(pt(x, y), vec2(w, h) * scale),
            CornerRadius::same(2),
            Stroke::new(1.4_f32, color),
            egui::StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Back => {
            line(&[[0.0, -6.0], [-6.0, 0.0], [0.0, 6.0]]);
            line(&[[-6.0, 0.0], [7.0, 0.0]]);
        }
        Icon::Sidebar => {
            box_(-8.0, -6.0, 16.0, 12.0);
            line(&[[-2.0, -6.0], [-2.0, 6.0]]);
        }
        Icon::Home => {
            line(&[
                [-8.0, 0.0],
                [0.0, -8.0],
                [8.0, 0.0],
                [6.0, 0.0],
                [6.0, 7.0],
                [2.0, 7.0],
                [2.0, 2.0],
                [-2.0, 2.0],
                [-2.0, 7.0],
                [-6.0, 7.0],
                [-6.0, 0.0],
                [-8.0, 0.0],
            ]);
        }
        Icon::Tasks => {
            box_(-6.0, -8.0, 12.0, 16.0);
            line(&[[-3.0, -3.0], [3.0, -3.0]]);
            line(&[[-3.0, 1.0], [3.0, 1.0]]);
            line(&[[-3.0, 5.0], [1.5, 5.0]]);
        }
        Icon::Applications => {
            for x in [-7.0, 1.0] {
                for y in [-7.0, 1.0] {
                    box_(x, y, 6.0, 6.0);
                }
            }
        }
        Icon::Plugins => line(&[
            [-7.0, -4.0],
            [-2.0, -4.0],
            [-2.0, -7.0],
            [2.0, -7.0],
            [2.0, -4.0],
            [7.0, -4.0],
            [7.0, 1.0],
            [4.0, 1.0],
            [4.0, 6.0],
            [-1.0, 6.0],
            [-1.0, 3.0],
            [-7.0, 3.0],
            [-7.0, -4.0],
        ]),
        Icon::Settings => {
            for (y, mark) in [(-5.0, -2.0), (0.0, 3.0), (5.0, -3.0)] {
                line(&[[-7.0, y], [7.0, y]]);
                line(&[[mark, y - 2.0], [mark, y + 2.0]]);
            }
        }
        Icon::Drivers => {
            line(&[[-4.0, -8.0], [-4.0, -3.0]]);
            line(&[[4.0, -8.0], [4.0, -3.0]]);
            line(&[
                [-6.0, -3.0],
                [6.0, -3.0],
                [5.0, 3.0],
                [2.0, 6.0],
                [-2.0, 6.0],
                [-5.0, 3.0],
                [-6.0, -3.0],
            ]);
            line(&[[0.0, 6.0], [0.0, 9.0]]);
        }
        Icon::Disconnect => {
            line(&[[0.0, -7.0], [-6.0, -7.0], [-6.0, 7.0], [0.0, 7.0]]);
            line(&[[-2.0, 0.0], [7.0, 0.0]]);
            line(&[[3.0, -4.0], [7.0, 0.0], [3.0, 4.0]]);
        }
        Icon::Add => {
            line(&[[-5.0, 0.0], [5.0, 0.0]]);
            line(&[[0.0, -5.0], [0.0, 5.0]]);
        }
        Icon::Send => {
            line(&[[-5.0, -1.0], [0.0, -6.0], [5.0, -1.0]]);
            line(&[[0.0, -6.0], [0.0, 6.0]]);
        }
        Icon::Project => {
            box_(-8.0, -3.0, 16.0, 11.0);
            line(&[[-3.0, -3.0], [-3.0, -6.0], [3.0, -6.0], [3.0, -3.0]]);
            line(&[[-7.0, 1.0], [7.0, 1.0]]);
        }
        Icon::Agent => {
            painter.circle_stroke(pt(0.0, 0.0), 7.0 * scale, Stroke::new(1.4_f32, color));
            painter.circle_filled(pt(-2.5, -1.0), 1.0 * scale, color);
            painter.circle_filled(pt(2.5, -1.0), 1.0 * scale, color);
        }
    }
}
