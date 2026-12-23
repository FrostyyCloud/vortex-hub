//! Downloads dos launchers: andamento, velocidade e histórico.
use super::home::PAD;
use super::kit::*;
use super::{App, Page, art};
use crate::core::installs;
use crate::core::types::{InstallState, platform_label};
use egui::{Align2, Id, Mesh, Rect, ScrollArea, Sense, Shape, Stroke, Ui, pos2, vec2};
use lucide_icons::Icon;

fn status(i: &InstallState) -> &'static str {
    match i.status {
        "queued" if i.phase == "waiting" => "Esperando sua confirmação no launcher",
        "queued" => "Na fila",
        "paused" => "Pausado",
        "preallocating" => "Reservando espaço",
        "verifying" | "validating" => "Verificando arquivos",
        "staging" | "installing" | "committing" => "Instalando",
        "stopping" => "Parando",
        _ if i.kind == "update" => "Atualizando",
        _ => "Baixando",
    }
}

impl App {
    pub(super) fn downloads(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink(false).id_salt("downloads").show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: by(10, 18), bottom: 40 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                label(ui, "Downloads", headline(32.0), TEXT);
                let list: Vec<InstallState> = self.installs.values().cloned().collect();
                if list.is_empty() {
                    panel(ui, |ui| {
                        label(ui, "Nada baixando agora", title(20.0), TEXT);
                        label(ui, "Instale um jogo da sua conta e acompanhe por aqui. Quem baixa é o launcher oficial.", body(14.5), soft());
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if button(ui, Some(Icon::Cloud), "Ver jogos da conta", Kind::Primary(self.accent)).clicked() {
                                self.go(Page::Account);
                            }
                            for p in ["steam", "epic"] {
                                if button(ui, Some(Icon::ExternalLink), &format!("Abrir {}", platform_label(p)), Kind::Glass).clicked() {
                                    self.bg(move || installs::open_platform(p), App::report);
                                }
                            }
                        });
                    });
                }
                for i in &list {
                    self.download(ui, i);
                }
                self.download_history(ui);
            });
        });
    }

    fn download(&mut self, ui: &mut Ui, i: &InstallState) {
        let g = self.find(i.game_id);
        let name = g.as_ref().map_or("Jogo", |g| &g.name).to_string();
        let accent = self.accent;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 268.0), Sense::hover());
        let p = ui.painter().clone();
        slab(&p, r);
        let cover = Rect::from_min_size(r.min + vec2(18.0, 18.0), vec2(154.0, 232.0));
        p.rect_filled(cover, 10.0, black(0.4));
        if let Some(pic) = g.as_ref().and_then(|g| g.images.get("cover").cloned()).and_then(|s| self.art.image(&s, 154.0, ui.ctx())) {
            art::cover(&p, cover, 10, &pic, 1.0);
        }
        let x = cover.right() + 24.0;
        let right = r.right() - 24.0;
        let t = elide(&p, &name, title(24.0), TEXT, right - x - 330.0);
        p.galley(pos2(x, r.top() + 18.0), t, TEXT);
        p.text(pos2(x, r.top() + 52.0), Align2::LEFT_TOP, format!("{} pela {}", status(i), platform_label(&i.platform)), body(14.0), soft());
        let b = Rect::from_min_max(pos2(right - 320.0, r.top() + 18.0), pos2(right, r.top() + 56.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(b).id_salt(i.game_id).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let plat = i.platform.clone();
        if button(&mut c, Some(Icon::ExternalLink), "Pausar ou cancelar no launcher", Kind::Glass).clicked() {
            self.bg(move || installs::open_platform(&plat), App::report);
        }

        let bar_r = Rect::from_min_max(pos2(x, r.top() + 86.0), pos2(right - 66.0, r.top() + 94.0));
        match i.progress {
            Some(t) => {
                let k = ease(ui.ctx(), ("dl", i.game_id), t as f32, 4.0);
                bar(&p, bar_r, k, accent);
                p.text(pos2(right, bar_r.center().y), Align2::RIGHT_CENTER, format!("{:.0}%", t * 100.0), title(19.0), TEXT);
            }
            None => busy_bar(ui, bar_r.with_max_x(right), accent),
        }

        let dash = || "—".to_string();
        let speed = |v: Option<f64>| v.map_or_else(dash, |v| format!("{}/s", bytes(v)));
        let done = match (i.bytes_done, i.bytes_total) {
            (Some(a), Some(t)) => format!("{} de {}", bytes(a as f64), bytes(t as f64)),
            (Some(a), _) => bytes(a as f64),
            _ => dash(),
        };
        let mut facts = vec![(speed(i.speed), "velocidade"), (speed(i.peak_speed), "pico"), (i.eta.map_or_else(dash, eta), "restante"), (done, "baixado")];
        if let (Some(a), Some(t)) = (i.disk_done, i.disk_total.filter(|t| *t > 0)) {
            facts.push((format!("{:.0}%", a as f64 / t as f64 * 100.0), "gravado no disco"));
        }
        // "18 GB de 42 GB" precisa de mais espaço que os outros.
        let share = |l: &str| if l == "baixado" { 1.5 } else { 1.0 };
        let unit = (right - x) / facts.iter().map(|f| share(f.1)).sum::<f32>();
        let mut at = x;
        for (v, l) in &facts {
            let w = unit * share(l);
            let o = pos2(at, r.top() + 110.0);
            at += w;
            let t = elide(&p, v, strong(16.0), TEXT, w - 8.0);
            p.galley(o, t, TEXT);
            p.text(o + vec2(0.0, 23.0), Align2::LEFT_TOP, l, body(12.5), muted());
        }
        let chart = Rect::from_min_max(pos2(x, r.top() + 172.0), pos2(right, r.bottom() - 18.0));
        self.speed_chart(ui, chart, i);
    }

    /// Área da velocidade ao longo do tempo, com leitura no ponteiro.
    fn speed_chart(&self, ui: &mut Ui, r: Rect, i: &InstallState) {
        let p = ui.painter().clone();
        p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, white(0.14)));
        let max = i.samples.iter().copied().max().unwrap_or(0) as f32;
        if i.samples.len() < 2 || max <= 0.0 {
            p.text(r.center(), Align2::CENTER_CENTER, "A velocidade aparece assim que os dados chegarem", body(13.0), muted());
            return;
        }
        // Sempre 90 amostras de largura (3 min): o gráfico cresce da direita para a esquerda.
        let n = i.samples.len();
        let step = r.width() / 89.0;
        let pt = |k: usize| pos2(r.right() - step * (n - 1 - k) as f32, r.bottom() - r.height() * (i.samples[k] as f32 / max) * 0.92);
        let mut m = Mesh::default();
        for k in 0..n {
            let a = pt(k);
            m.colored_vertex(a, self.accent.gamma_multiply(0.42));
            m.colored_vertex(pos2(a.x, r.bottom()), self.accent.gamma_multiply(0.04));
            if k > 0 {
                let b = k as u32 * 2;
                m.add_triangle(b - 2, b - 1, b);
                m.add_triangle(b - 1, b + 1, b);
            }
        }
        p.add(m);
        p.add(Shape::line((0..n).map(pt).collect(), Stroke::new(2.0, self.accent)));
        let res = ui.interact(r, Id::unique(("speed", i.game_id)), Sense::hover());
        if let Some(h) = res.hover_pos() {
            let back = ((r.right() - h.x) / step).round() as usize;
            if back < n {
                let a = pt(n - 1 - back);
                p.vline(a.x, r.y_range(), Stroke::new(1.0, white(0.3)));
                p.circle(a, 4.5, self.accent, Stroke::new(2.0, TEXT));
                res.on_hover_text_at_pointer(format!("{}/s", bytes(i.samples[n - 1 - back] as f64)));
            }
        }
    }

    fn download_history(&mut self, ui: &mut Ui) {
        if self.history.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            label(ui, "Concluídos", title(20.0), TEXT);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, None, "Limpar lista", Kind::Glass).clicked() {
                    self.act(installs::clear_history);
                }
            });
        });
        let list = self.history.clone();
        panel(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for h in &list {
                let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                let p = ui.painter().clone();
                p.rect_filled(r.expand2(vec2(8.0, 0.0)), rad(), white(0.06 * hover(&res)));
                let t = elide(&p, &h.name, strong(14.5), TEXT, r.width() * 0.42);
                p.galley(pos2(r.left(), r.top() + 5.0), t, TEXT);
                let kind = if h.kind == "update" { "Atualização" } else { "Instalação" };
                p.text(pos2(r.left(), r.top() + 25.0), Align2::LEFT_TOP, format!("{kind} pela {}", platform_label(&h.platform)), body(12.5), muted());
                let col = |k: f32, v: String, l: &str| {
                    let x = r.left() + r.width() * k;
                    p.text(pos2(x, r.top() + 5.0), Align2::LEFT_TOP, v, body(14.0), soft());
                    p.text(pos2(x, r.top() + 25.0), Align2::LEFT_TOP, l, body(12.5), muted());
                };
                if let Some(b) = h.bytes.filter(|b| *b > 0) {
                    col(0.46, bytes(b as f64), "baixado");
                }
                if let Some(v) = h.avg_speed.filter(|v| *v > 0) {
                    col(0.62, format!("{}/s", bytes(v as f64)), "média");
                }
                col(0.78, eta((h.finished_at - h.started_at) / 1000), "duração");
                p.text(pos2(r.right(), r.center().y), Align2::RIGHT_CENTER, ago(h.finished_at), body(13.0), muted());
                if res.clicked() && self.find(h.game_id).is_some() {
                    self.go(Page::Game(h.game_id));
                }
            }
        });
    }
}
