#![windows_subsystem = "windows"]
mod sys;
use eframe::egui;
use global_hotkey::{hotkey::{Code, HotKey}, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde::{Deserialize, Serialize};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};

#[derive(Serialize, Deserialize, Clone, Default)]
struct Macro { category: String, name: String, lines: String }
#[derive(Deserialize)]
struct Entry { title: String, keywords: Vec<String>, text: String }

const INJURIES: [&str; 8] = ["střelné poranění", "bodná rána", "řezná rána", "zlomenina", "pohmoždění", "otřes mozku", "popáleniny", "tržná rána"];
const PARTS: [&str; 7] = ["hlava", "hrudník", "břicho", "levá ruka", "pravá ruka", "levá noha", "pravá noha"];
const CARE: [&str; 8] = ["zástava krvácení", "tlakový obvaz", "šití", "dlaha", "RTG", "CT", "analgetika", "infuze"];

#[derive(PartialEq)]
enum Tab { Report, Macros, Book, Feedback }

struct App {
    tab: Tab,
    patient: String, doctor: String, note: String,
    inj: [bool; 8], parts: [bool; 7], care: [bool; 8],
    macros: Vec<Macro>, draft: Macro,
    selected: Arc<Mutex<String>>, stop: Arc<AtomicBool>, busy: Arc<AtomicBool>,
    _hotkeys: Option<GlobalHotKeyManager>,
    book: Vec<Entry>, query: String, heard: Arc<Mutex<Option<Result<String, String>>>>,
    server: String, feedback: String, status: String,
}

fn picks(ui: &mut egui::Ui, title: &str, names: &[&str], on: &mut [bool]) {
    ui.strong(title);
    ui.horizontal_wrapped(|ui| for (n, v) in names.iter().zip(on) { ui.toggle_value(v, *n); });
}
fn joined(names: &[&str], on: &[bool]) -> String {
    let v: Vec<_> = names.iter().zip(on).filter(|(_, o)| **o).map(|(n, _)| *n).collect();
    if v.is_empty() { "-".into() } else { v.join(", ") }
}
fn load_book() -> Vec<Entry> {
    std::fs::read_to_string("encyclopedia.json").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

impl App {
    fn new() -> Self {
        let selected = Arc::new(Mutex::new(String::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let busy = Arc::new(AtomicBool::new(false));
        // F9 spustí vybrané makro, F10 ho zastaví, i když je v popředí hra.
        let (run, halt) = (HotKey::new(None, Code::F9), HotKey::new(None, Code::F10));
        let manager = GlobalHotKeyManager::new().ok();
        if let Some(m) = &manager {
            if m.register(run).is_err() || m.register(halt).is_err() { sys::log("F9/F10 obsazené"); }
        }
        let (sel, st, bs) = (selected.clone(), stop.clone(), busy.clone());
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Released { return; }
            if e.id == halt.id() { st.store(true, Ordering::SeqCst); }
            if e.id == run.id() { sys::run_macro(sel.lock().unwrap().clone(), st.clone(), bs.clone()); }
        }));
        sys::log("start");
        Self {
            tab: Tab::Report, patient: String::new(), doctor: String::new(), note: String::new(),
            inj: [false; 8], parts: [false; 7], care: [false; 8],
            macros: std::fs::read_to_string("macros.json").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
            draft: Macro::default(), selected, stop, busy, _hotkeys: manager,
            book: load_book(), query: String::new(), heard: Default::default(),
            server: std::fs::read_to_string("server.txt").unwrap_or(format!("https://github.com/{}/releases/latest/download", option_env!("GITHUB_REPOSITORY").unwrap_or(""))).trim().into(),
            feedback: String::new(), status: String::new(),
        }
    }

    fn report(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| { ui.label("Pacient"); ui.text_edit_singleline(&mut self.patient); });
        ui.horizontal(|ui| { ui.label("Lékař"); ui.text_edit_singleline(&mut self.doctor); });
        picks(ui, "Zranění", &INJURIES, &mut self.inj);
        picks(ui, "Lokalizace", &PARTS, &mut self.parts);
        picks(ui, "Ošetření", &CARE, &mut self.care);
        ui.strong("Poznámka");
        ui.text_edit_multiline(&mut self.note);
        let text = format!("LÉKAŘSKÁ ZPRÁVA ({})\nPacient: {}\nLékař: {}\nZranění: {}\nLokalizace: {}\nOšetření: {}\nPoznámka: {}",
            chrono::Local::now().format("%d.%m.%Y %H:%M"), self.patient, self.doctor,
            joined(&INJURIES, &self.inj), joined(&PARTS, &self.parts), joined(&CARE, &self.care), self.note);
        ui.separator();
        ui.monospace(&text);
        ui.horizontal(|ui| {
            if ui.button("📋 Kopírovat").clicked() { ui.output_mut(|o| o.copied_text = text.clone()); }
            if ui.button("Nová zpráva").clicked() {
                self.patient.clear(); self.note.clear();
                self.inj = [false; 8]; self.parts = [false; 7]; self.care = [false; 8];
            }
        });
    }

    fn macros_tab(&mut self, ui: &mut egui::Ui) {
        ui.label("Klikni na makro, přepni do hry a stiskni F9. F10 zastaví.");
        let mut cats: Vec<String> = self.macros.iter().map(|m| m.category.clone()).collect();
        cats.sort(); cats.dedup();
        for c in cats {
            ui.collapsing(c.clone(), |ui| for m in self.macros.iter().filter(|m| m.category == c) {
                let on = *self.selected.lock().unwrap() == m.lines;
                if ui.selectable_label(on, &m.name).clicked() {
                    *self.selected.lock().unwrap() = m.lines.clone();
                    self.draft = m.clone();
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| { ui.label("Kategorie"); ui.text_edit_singleline(&mut self.draft.category); });
        ui.horizontal(|ui| { ui.label("Název"); ui.text_edit_singleline(&mut self.draft.name); });
        ui.add(egui::TextEdit::multiline(&mut self.draft.lines).hint_text("/me si nasadí rukavice\n/do Rukavice nasazeny.\nwait 3").desired_width(f32::INFINITY));
        ui.horizontal(|ui| {
            let save = ui.button("Uložit").clicked() && !self.draft.name.is_empty();
            let del = ui.button("Smazat").clicked();
            if save || del {
                self.macros.retain(|m| !(m.name == self.draft.name && m.category == self.draft.category));
                if save { self.macros.push(self.draft.clone()); }
                *self.selected.lock().unwrap() = if save { self.draft.lines.clone() } else { String::new() };
                if let Err(e) = std::fs::write("macros.json", serde_json::to_string_pretty(&self.macros).unwrap()) { self.status = e.to_string(); }
            }
        });
    }

    fn book_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(r) = self.heard.lock().unwrap().take() {
            match r { Ok(t) => { self.query = t; self.status.clear(); } Err(e) => self.status = e }
        }
        ui.horizontal(|ui| {
            for (label, loopback) in [("🎤 Můj hlas (7 s)", false), ("🔊 Zvuk ze hry (7 s)", true)] {
                if ui.button(label).clicked() {
                    self.status = "Nahrávám a přepisuji…".into();
                    sys::listen(loopback, self.heard.clone());
                }
            }
            if ui.button("Stáhnout encyklopedii").clicked() {
                let r = ureq::get(&format!("{}/encyclopedia.json", self.server)).call()
                    .map_err(|e| e.to_string()).and_then(|r| r.into_string().map_err(|e| e.to_string()))
                    .and_then(|s| std::fs::write("encyclopedia.json", s).map_err(|e| e.to_string()));
                self.status = r.err().unwrap_or("Staženo.".into());
                self.book = load_book();
            }
        });
        ui.text_edit_singleline(&mut self.query);
        let q = self.query.to_lowercase();
        for e in self.book.iter().filter(|e| q.trim().is_empty() || q.contains(&e.title.to_lowercase())
            || e.title.to_lowercase().contains(q.trim()) || e.keywords.iter().any(|k| !k.is_empty() && q.contains(&k.to_lowercase()))) {
            ui.group(|ui| { ui.strong(&e.title); ui.label(&e.text); });
        }
    }

    fn feedback_tab(&mut self, ui: &mut egui::Ui) {
        ui.label("Zpětná vazba");
        ui.text_edit_multiline(&mut self.feedback);
        if ui.button("Odeslat").clicked() && !self.feedback.trim().is_empty() {
            let text: String = format!("{}: {}", self.doctor, self.feedback).chars().take(1900).collect();
            let hook = option_env!("FEEDBACK_WEBHOOK").unwrap_or("");
            match ureq::post(hook).send_json(serde_json::json!({"content": text, "allowed_mentions": {"parse": []}})) {
                Ok(_) => { self.feedback.clear(); self.status = "Odesláno.".into(); }
                Err(_) => self.status = "Odeslání se nepovedlo.".into(),
            }
        }
        if ui.button("Zkontrolovat aktualizaci").clicked() {
            self.status = sys::update(&self.server).unwrap_or_else(|e| e.to_string());
            sys::log(&self.status);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        egui::TopBottomPanel::top("t").show(ctx, |ui| ui.horizontal(|ui| {
            for (t, n) in [(Tab::Report, "Zpráva"), (Tab::Macros, "Makra"), (Tab::Book, "Encyklopedie"), (Tab::Feedback, "Zpětná vazba")] {
                ui.selectable_value(&mut self.tab, t, n);
            }
        }));
        egui::TopBottomPanel::bottom("s").show(ctx, |ui| ui.label(&self.status));
        egui::CentralPanel::default().show(ctx, |ui| egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Report => self.report(ui),
            Tab::Macros => self.macros_tab(ui),
            Tab::Book => self.book_tab(ui),
            Tab::Feedback => self.feedback_tab(ui),
        }));
    }
}

fn main() -> eframe::Result<()> {
    let mut o = eframe::NativeOptions::default();
    if let Ok(i) = eframe::icon_data::from_png_bytes(include_bytes!("../logo.png")) {
        o.viewport = o.viewport.with_icon(i);
    }
    eframe::run_native("Pillbox Medical Center", o, Box::new(|_| Box::new(App::new())))
}
