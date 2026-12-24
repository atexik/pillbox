#![windows_subsystem = "windows"]
mod macros;
mod sys;
use eframe::egui::{self, Color32, RichText};
use global_hotkey::{hotkey::{Code, HotKey}, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use macros::{Mac, Step};
use std::sync::{Arc, Mutex};

const BLUE: Color32 = Color32::from_rgb(70, 125, 240);
const CARD: Color32 = Color32::from_rgb(29, 28, 33);

// název | provedené úkony (;) | léky a materiál (;)
const CASES: [&str; 8] = [
 "Střelné poranění – škrábnutí|Povrchová rána po škrábnutí projektilem propláchnuta, vydezinfikována a přelepena sterilním krytím.|Sterilní krytí;Fyziologický roztok;Dezinfekce",
 "Střelné poranění|Zastaveno krvácení tlakovým obvazem.;Zajištěn žilní vstup a podána analgezie.;Proveden RTG snímek k lokalizaci projektilu.;Projektil chirurgicky vyjmut, rána vyčištěna a sešita.|Tlakový obvaz;Fentanyl;Fyziologický roztok;Dezinfekce;Šicí materiál",
 "Bodná rána|Zastaveno krvácení.;Proveden ultrazvuk k vyloučení vnitřního krvácení.;Rána vyčištěna, sešita a sterilně překryta.|Lidokain;Dezinfekce;Šicí materiál;Sterilní krytí",
 "Řezná rána|Rána propláchnuta a vydezinfikována.;Provedeno místní znecitlivění a sutura.;Přiloženo sterilní krytí.|Lidokain;Dezinfekce;Šicí materiál;Sterilní krytí",
 "Zlomenina|Končetina znehybněna.;Proveden RTG snímek, potvrzena zlomenina.;Provedena repozice a přiložena sádrová fixace.|Ibuprofen;Sádra;Dlaha",
 "Dopravní nehoda|Provedeno vyšetření dle ABCDE.;Proveden RTG a CT snímek.;Ošetřeny oděrky a pohmožděniny.|Krční límec;Paracetamol;Dezinfekce;Sterilní krytí",
 "Otřes mozku|Provedeno neurologické vyšetření.;Provedeno CT hlavy bez známek krvácení.;Pacient ponechán na krátké observaci.|Paracetamol",
 "Popáleniny|Popálená plocha ochlazena.;Přiloženo sterilní krytí na popáleniny.;Podána analgezie a infuze.|Krytí na popáleniny;Fyziologický roztok;Fentanyl",
];
const ARRIVAL: [&str; 3] = ["Pacient přivezen výjedovou jednotkou v bezvědomí.", "Pacient přivezen výjedovou jednotkou při vědomí.", "Pacient se dostavil do nemocnice po vlastní ose."];
const END: [&str; 3] = ["Pacient probuzen, poučen a propuštěn.", "Pacient poučen o klidovém režimu a propuštěn.", "Pacient hospitalizován k další observaci."];

#[derive(PartialEq, Clone, Copy)]
enum Tab { Report, Macros, Book, Feedback }

struct App {
    tab: Tab, logo: egui::TextureHandle,
    case: usize, arrival: usize, end: usize, done: Vec<bool>, text: String,
    macros: Arc<Mutex<Vec<Mac>>>, sel: usize, bulk: String, _keys: Option<GlobalHotKeyManager>,
    query: String, heard: Arc<Mutex<Option<Result<String, String>>>>,
    server: String, feedback: String, status: String,
}

fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none().fill(CARD).rounding(12.0).inner_margin(16.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).color(BLUE).strong().size(13.0));
        ui.separator();
        add(ui);
    });
    ui.add_space(10.0);
}
fn copy(text: &str, html: Option<String>) -> String {
    let r = arboard::Clipboard::new().and_then(|mut c| match html { Some(h) => c.set_html(h, Some(text.to_string())), None => c.set_text(text) });
    r.map(|_| "Zkopírováno.".into()).unwrap_or_else(|e| e.to_string())
}
// MDT má formátovaný editor, proto tučný úvod a odrážky jako HTML.
fn html(text: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (mut out, mut list) = (String::new(), false);
    for (i, l) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let item = l.strip_prefix("• ");
        if item.is_some() != list { out += if list { "</ul>" } else { "<ul>" }; list = !list; }
        out += &match item { Some(x) => format!("<li>{}</li>", esc(x)), None if i == 0 => format!("<p><strong>{}</strong></p>", esc(l)), None => format!("<p>{}</p>", esc(l)) };
    }
    if list { out += "</ul>"; }
    out
}
fn part(case: usize, i: usize) -> Vec<&'static str> { CASES[case].split('|').nth(i).unwrap_or("").split(';').collect() }

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let mut v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(21, 20, 25);
        v.selection.bg_fill = BLUE;
        v.selection.stroke.color = Color32::WHITE;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] { w.rounding = 8.0.into(); }
        cc.egui_ctx.set_visuals(v);
        cc.egui_ctx.style_mut(|s| { s.spacing.button_padding = egui::vec2(12.0, 7.0); s.spacing.item_spacing = egui::vec2(8.0, 8.0); });
        let i = eframe::icon_data::from_png_bytes(include_bytes!("../logo.png")).unwrap_or_default();
        let logo = cc.egui_ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), Default::default());

        let saved = std::fs::read_to_string("steps.json").ok().and_then(|s| serde_json::from_str(&s).ok());
        let macros = Arc::new(Mutex::new(saved.unwrap_or_else(|| vec![Mac { category: "Výjezd".into(), name: "Kanyla".into(), key: 1,
            steps: macros::from_lines("/me připraví set na kanylu a vydezinfikuje místo vpichu.\n/me zavede periferní kanylu a zafixuje ji.\n/do Kanyla je zavedená a průchozí.") }])));
        // Numerická klávesnice: 1–9 spouští makra, 0 zastaví.
        let codes = [Code::Numpad0, Code::Numpad1, Code::Numpad2, Code::Numpad3, Code::Numpad4, Code::Numpad5, Code::Numpad6, Code::Numpad7, Code::Numpad8, Code::Numpad9];
        let keys = GlobalHotKeyManager::new().ok();
        let ids: Vec<u32> = codes.iter().map(|c| { let h = HotKey::new(None, *c); if let Some(k) = &keys { if k.register(h).is_err() { sys::log("klávesa obsazená"); } } h.id() }).collect();
        let shared = macros.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Released { return; }
            match ids.iter().position(|id| *id == e.id) {
                Some(0) => macros::STOP.store(true, std::sync::atomic::Ordering::SeqCst),
                Some(n) => { let s = shared.lock().unwrap().iter().find(|m| m.key as usize == n).map(|m| m.steps.clone()); if let Some(s) = s { macros::run(s); } }
                None => {}
            }
        }));
        let mut app = Self { tab: Tab::Report, logo, case: 0, arrival: 0, end: 0, done: vec![], text: String::new(),
            macros, sel: 0, bulk: String::new(), _keys: keys, query: String::new(), heard: Default::default(),
            server: std::fs::read_to_string("server.txt").unwrap_or(format!("https://github.com/{}/releases/latest/download", option_env!("GITHUB_REPOSITORY").unwrap_or(""))).trim().into(),
            feedback: String::new(), status: String::new() };
        app.pick(0);
        app
    }
    fn pick(&mut self, case: usize) { self.case = case; self.done = vec![true; part(case, 1).len()]; self.compose(); }
    fn compose(&mut self) {
        let items: String = part(self.case, 1).iter().zip(&self.done).filter(|(_, d)| **d).map(|(t, _)| format!("• {t}\n")).collect();
        self.text = format!("{}\n{items}{}", ARRIVAL[self.arrival], END[self.end]);
    }

    fn report(&mut self, ui: &mut egui::Ui) {
        card(ui, "PŘÍPAD", |ui| { ui.horizontal_wrapped(|ui| for (i, c) in CASES.iter().enumerate() {
            if ui.selectable_label(self.case == i, c.split('|').next().unwrap_or("")).clicked() { self.pick(i); }
        }); });
        card(ui, "PRŮBĚH", |ui| {
            let old = (self.arrival, self.end, self.done.clone());
            for (i, a) in ARRIVAL.iter().enumerate() { ui.radio_value(&mut self.arrival, i, *a); }
            ui.separator();
            for (t, d) in part(self.case, 1).iter().zip(self.done.iter_mut()) { ui.checkbox(d, *t); }
            ui.separator();
            for (i, e) in END.iter().enumerate() { ui.radio_value(&mut self.end, i, *e); }
            if old != (self.arrival, self.end, self.done.clone()) { self.compose(); }
        });
        card(ui, "LÉKAŘSKÁ ZPRÁVA (lze upravit)", |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.text).desired_width(f32::INFINITY).desired_rows(7));
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("Kopírovat zprávu").fill(BLUE)).clicked() { self.status = copy(&self.text, Some(html(&self.text))); }
                let title = CASES[self.case].split('|').next().unwrap_or("");
                if ui.button("Kopírovat název").clicked() { self.status = copy(title, None); }
            });
            ui.label("Použité léky (kliknutím zkopíruješ):");
            ui.horizontal_wrapped(|ui| for m in part(self.case, 2) { if ui.button(m).clicked() { self.status = copy(m, None); } });
        });
    }

    fn macro_tab(&mut self, ui: &mut egui::Ui) {
        let mut all = self.macros.lock().unwrap().clone();
        let before = all.clone();
        card(ui, "MAKRA  •  ve hře Num 1–9 spustí, Num 0 zastaví", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, m) in all.iter().enumerate() { ui.selectable_value(&mut self.sel, i, format!("{} / {}  [{}]", m.category, m.name, m.key)); }
                if ui.button("+ Nové").clicked() { all.push(Mac { category: "Ošetření".into(), name: "Nové".into(), key: 0, steps: vec![] }); self.sel = all.len() - 1; }
            });
        });
        let mut delete = false;
        if let Some(m) = all.get_mut(self.sel) {
            card(ui, "NASTAVENÍ", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Kategorie"); ui.add(egui::TextEdit::singleline(&mut m.category).desired_width(120.0));
                    ui.label("Název"); ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(160.0));
                    ui.label("Num"); ui.add(egui::DragValue::new(&mut m.key).clamp_range(0..=9));
                    delete = ui.button("Smazat makro").clicked();
                });
                ui.add(egui::TextEdit::multiline(&mut self.bulk).hint_text("Vlož řádky /me a /do, každý zvlášť").desired_width(f32::INFINITY));
                if ui.button("Vytvořit kroky z textu").clicked() && !self.bulk.trim().is_empty() { m.steps.extend(macros::from_lines(&self.bulk)); self.bulk.clear(); }
            });
            card(ui, "KROKY", |ui| {
                let (mut remove, mut up) = (None, None);
                for (i, s) in m.steps.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("▲").clicked() { up = Some(i); }
                        if ui.small_button("✖").clicked() { remove = Some(i); }
                        match s {
                            Step::Wait(t) => { ui.label("Čekat"); ui.add(egui::DragValue::new(t).speed(0.1).clamp_range(0.0..=60.0).suffix(" s")); }
                            Step::Down(k) => { ui.label("Stisknout ↓"); ui.add(egui::TextEdit::singleline(k).desired_width(60.0)); }
                            Step::Up(k) => { ui.label("Pustit ↑"); ui.add(egui::TextEdit::singleline(k).desired_width(60.0)); }
                            Step::Text(t) => { ui.label("Text"); ui.add(egui::TextEdit::singleline(t).desired_width(f32::INFINITY)); }
                        }
                    });
                }
                if let Some(i) = remove { m.steps.remove(i); } else if let Some(i) = up.filter(|i| *i > 0) { m.steps.swap(i, i - 1); }
                ui.horizontal(|ui| {
                    if ui.button("+ Čekání").clicked() { m.steps.push(Step::Wait(1.0)); }
                    if ui.button("+ Stisk").clicked() { m.steps.push(Step::Down("T".into())); }
                    if ui.button("+ Puštění").clicked() { m.steps.push(Step::Up("T".into())); }
                    if ui.button("+ Text").clicked() { m.steps.push(Step::Text("/me ".into())); }
                });
            });
        }
        if delete { all.remove(self.sel); self.sel = 0; }
        if all != before {
            if let Err(e) = std::fs::write("steps.json", serde_json::to_string_pretty(&all).unwrap()) { self.status = e.to_string(); }
            *self.macros.lock().unwrap() = all;
        }
    }

    fn book(&mut self, ui: &mut egui::Ui) {
        if let Some(r) = self.heard.lock().unwrap().take() { match r { Ok(t) => { self.query = t; self.status.clear(); } Err(e) => self.status = e } }
        let load = || std::fs::read_to_string("encyclopedia.json").ok().and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok()).unwrap_or_default();
        card(ui, "ENCYKLOPEDIE", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Můj hlas (7 s)").clicked() { self.status = "Poslouchám…".into(); sys::listen(false, self.heard.clone()); }
                if ui.button("Zvuk ze hry (7 s)").clicked() { self.status = "Poslouchám…".into(); sys::listen(true, self.heard.clone()); }
                if ui.button("Stáhnout").clicked() {
                    let r = ureq::get(&format!("{}/encyclopedia.json", self.server)).call().map_err(|e| e.to_string())
                        .and_then(|r| r.into_string().map_err(|e| e.to_string())).and_then(|s| std::fs::write("encyclopedia.json", s).map_err(|e| e.to_string()));
                    self.status = r.err().unwrap_or("Staženo.".into());
                }
            });
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Hledat…").desired_width(f32::INFINITY));
        });
        let q = self.query.trim().to_lowercase();
        for e in load() {
            let title = e["title"].as_str().unwrap_or("");
            let hit = q.is_empty() || title.to_lowercase().contains(&q) || e["keywords"].as_array().map_or(false, |k| k.iter().filter_map(|k| k.as_str()).any(|k| q.contains(k)));
            if hit { card(ui, title, |ui| { ui.label(e["text"].as_str().unwrap_or("")); }); }
        }
    }

    fn feedback_tab(&mut self, ui: &mut egui::Ui) {
        card(ui, "ZPĚTNÁ VAZBA", |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.feedback).desired_width(f32::INFINITY));
            if ui.button("Odeslat").clicked() && !self.feedback.trim().is_empty() {
                let text: String = self.feedback.chars().take(1900).collect();
                match ureq::post(option_env!("FEEDBACK_WEBHOOK").unwrap_or("")).send_json(serde_json::json!({"content": text, "allowed_mentions": {"parse": []}})) {
                    Ok(_) => { self.feedback.clear(); self.status = "Odesláno.".into(); }
                    Err(_) => self.status = "Odeslání se nepovedlo.".into(),
                }
            }
        });
        if ui.button("Zkontrolovat aktualizaci").clicked() { self.status = sys::update(&self.server).unwrap_or_else(|e| e.to_string()); sys::log(&self.status); }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        egui::SidePanel::left("nav").exact_width(180.0).resizable(false).show(ctx, |ui| {
            ui.vertical_centered_justified(|ui| {
                ui.add_space(12.0);
                ui.image((self.logo.id(), egui::vec2(96.0, 96.0 * self.logo.aspect_ratio().recip())));
                ui.add_space(12.0);
                for (t, n) in [(Tab::Report, "Lékařská zpráva"), (Tab::Macros, "Makra"), (Tab::Book, "Encyklopedie"), (Tab::Feedback, "Zpětná vazba")] {
                    ui.selectable_value(&mut self.tab, t, n);
                }
            });
        });
        egui::TopBottomPanel::bottom("s").show(ctx, |ui| ui.label(&self.status));
        egui::CentralPanel::default().show(ctx, |ui| egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            Tab::Report => self.report(ui), Tab::Macros => self.macro_tab(ui), Tab::Book => self.book(ui), Tab::Feedback => self.feedback_tab(ui),
        }));
    }
}

fn main() -> eframe::Result<()> {
    let mut o = eframe::NativeOptions::default();
    o.viewport = o.viewport.with_inner_size([1000.0, 720.0]);
    if let Ok(i) = eframe::icon_data::from_png_bytes(include_bytes!("../logo.png")) { o.viewport = o.viewport.with_icon(i); }
    eframe::run_native("Pillbox Medical Center", o, Box::new(|cc| Box::new(App::new(cc))))
}
