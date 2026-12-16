//! 各席位的竞技场、手牌与秘密抽屉。公开投影只使用已亮牌面和独立的桌面位置号。

use crate::{
    actions::{Menu, Move},
    cards::{Effect, Spell},
    effects::Choice,
    state::{Attached, Board, Stage, Target},
};
use alloc::{format, string::String, vec, vec::Vec};
use plugin_sdk::abi::*;
use serde_json::{Value, json};

fn card(asset: &str, alt: impl Into<String>) -> TableCard {
    TableCard {
        instance_id: None,
        asset_id: asset.into(),
        alt: alt.into(),
        caption: None,
        detail: None,
        detail_placement: None,
        face_down: false,
        pick: None,
    }
}
fn zone(id: &str, slot: TableSlot, label: impl Into<String>, cards: Vec<TableCard>) -> TableZone {
    TableZone {
        id: id.into(),
        slot,
        label: label.into(),
        when_field: None,
        count: None,
        order_field: None,
        cards,
        drops: None,
        tokens: None,
    }
}
fn pick(key: &str, field: &str, value: Value) -> TablePick {
    TablePick {
        action_type: key.into(),
        field: field.into(),
        value,
        requires: vec![],
        target_ids: vec![],
        primary: true,
        await_drop: None,
        hint: None,
        confirm: Some(true),
    }
}
fn drop_card(key: &str, label: &str) -> TableDrop {
    TableDrop {
        action_type: key.into(),
        carry_from_field: "card_id".into(),
        label: label.into(),
        target_field: None,
        target_ids: None,
        confirm: Some(true),
    }
}
fn face(spell: Spell) -> TableCard {
    let info = spell.def();
    let mut c = card(info.key, info.name);
    c.detail = Some(spell.detail());
    c
}
fn ticket_text(tickets: &[u8]) -> String {
    tickets
        .iter()
        .map(|n| format!("{n}号"))
        .collect::<Vec<_>>()
        .join("、")
}

impl Board {
    fn display_line(&self, n: u8) -> crate::state::ScoreLine {
        self.outcome.as_ref().map_or_else(
            || self.score_line(n, false),
            |o| o.lines[usize::from(n - 1)].clone(),
        )
    }
    fn viewer_seat(&self, v: &ViewerContext) -> Option<usize> {
        (v.access == ViewerAccess::Player)
            .then(|| self.seat_index(&v.viewer_id))
            .flatten()
    }
    fn privileged(v: &ViewerContext) -> bool {
        matches!(
            v.access,
            ViewerAccess::GameMaster
                | ViewerAccess::AuthorizedSpectator
                | ViewerAccess::AuthorizedReplay
        )
    }
    fn ticket_count(&self, i: usize) -> usize {
        if self.stage == Stage::Bet {
            let n = self.seats.len();
            let offset = |s: usize| (s + n - self.starter) % n;
            if offset(i) >= offset(self.active) {
                return 0;
            }
        }
        self.mages[i].tickets.len()
    }
    fn summary(&self) -> String {
        let actor = &self.seats[self.active].display_name;
        match self.stage {
            Stage::Setup => self.note.clone(),
            Stage::Bet => {
                format!("{actor}秘密选择 1 至 3 张票。独押双奖，双押原奖，三押半奖进位。")
            }
            Stage::Play => format!("{} 轮到{actor}施法、弃牌查验或放弃。", self.note),
            Stage::Aim { .. } => format!("{actor}正在选择目标。"),
            Stage::Forget { .. } => self.note.clone(),
            Stage::Result => format!("{} 可进入补牌。", self.note),
            Stage::Refill => format!("{actor}可先弃任意张，再补牌。"),
            Stage::Over => format!(
                "{} {}",
                self.note,
                self.victory().map_or_else(String::new, |v| v.summary)
            ),
        }
    }
    fn public_state(&self) -> Value {
        let revealed = self.outcome.is_some();
        let arena:Vec<_>=self.fighters.iter().enumerate().map(|(i,f)|{
            let n=(i+1) as u8;let line=self.display_line(n);
            json!({"number":n,"name":f.def().name,"base":f.0,"undead":f.undead(),"visible_strength":line.strength,"visible_mana":line.mana,"visible_prize":line.prize,"ruling":line.ruling.name()})
        }).collect();
        let placed: Vec<_> = self
            .placed
            .iter()
            .map(|p| {
                let visible = revealed || !p.hidden();
                // 面板按公开位置归组，复制咒随原咒显示；席位昵称和斗士名称无需参与匹配。
                let fighter = match self.root_target(p) {
                    Target::Fighter(number) => Some(number),
                    _ => None,
                };
                json!({"place":p.serial,"on":self.target_label(p.target),"fighter":fighter,
                "name":visible.then(||p.spell.def().name),"down":!visible})
            })
            .collect();
        let mages:Vec<_>=self.mages.iter().enumerate().map(|(i,m)|json!({"actor_id":self.seats[i].actor_id,
            "gold":m.gold,"hand_count":m.hand.len(),"ticket_count":self.ticket_count(i),"passed":m.passed})).collect();
        let judge=self.judge.map(|j|json!({"name":j.card().1,"rule":j.detail(self.sample_class()),"sample_class":self.sample_class().map(|c|c.name()),
            "confused":self.has_effect(Target::Judge,Effect::Confusion)}));
        json!({"summary":self.summary(),"bribe_rule":self.bribe,"judge":judge,"arena":arena,"spells":placed,"mages":mages,
            "deck_count":self.stock.len(),"discards":self.discard.iter().map(|c|c.def().name).collect::<Vec<_>>(),
            "round_result":self.outcome,"victory":self.victory()})
    }
    fn secrets(&self, seat: usize) -> Value {
        let m = &self.mages[seat];
        let known: Vec<_> = self
            .placed
            .iter()
            .filter(|p| p.hidden() && p.known(seat))
            .map(|p| json!({"place":p.serial,"kind":p.spell.0}))
            .collect();
        let hand: Vec<_> = m
            .hand
            .iter()
            .map(|c| json!({"card_id":c.key(),"kind":c.spell.0}))
            .collect();
        let selected = if let Stage::Aim { card, .. } = self.stage {
            (self.active == seat).then(|| card.key())
        } else {
            None
        };
        json!({"hand":hand,"tickets":m.tickets,"known_spells":known,"selected":selected})
    }
    fn private_state(&self, v: &ViewerContext) -> Value {
        if let Some(i) = self.viewer_seat(v) {
            self.secrets(i)
        } else if Self::privileged(v) {
            json!({"seats":(0..self.mages.len()).map(|i|self.secrets(i)).collect::<Vec<_>>(),
            "field":self.placed.iter().map(|p|json!({"place":p.serial,"kind":p.spell.0})).collect::<Vec<_>>()})
        } else {
            json!({})
        }
    }
    fn drawer(&self, who: Option<usize>) -> Vec<SecretEntry> {
        let mut entries = Vec::new();
        for (i, m) in self
            .mages
            .iter()
            .enumerate()
            .filter(|(i, _)| who.is_none_or(|id| id == *i))
        {
            let name = &self.seats[i].display_name;
            if !m.tickets.is_empty() {
                entries.push(SecretEntry {
                    label: format!("{name}的押注"),
                    content: ticket_text(&m.tickets),
                    asset_id: Some(format!("ticket_{}", m.tickets[0])),
                });
            }
            for held in &m.hand {
                let s = held.spell.def();
                entries.push(SecretEntry {
                    label: format!("{name} · {}", s.name),
                    content: held.spell.detail(),
                    asset_id: Some(s.key.into()),
                });
            }
        }
        for p in self
            .placed
            .iter()
            .filter(|p| p.hidden() && who.is_none_or(|i| p.known(i)))
        {
            entries.push(SecretEntry {
                label: format!("{} · 第 {} 道暗咒", self.target_label(p.target), p.serial),
                content: format!("{} · {}", p.spell.def().name, p.spell.detail()),
                asset_id: Some(p.spell.def().key.into()),
            });
        }
        entries
    }
    fn table_spell(&self, p: &Attached) -> TableCard {
        let hidden = p.hidden() && self.outcome.is_none();
        let mut c = if hidden {
            card("back", "暗置赋予")
        } else {
            face(p.spell)
        };
        c.caption = Some(format!(
            "{} · #{} {}",
            self.target_label(p.target),
            p.serial,
            c.alt
        ));
        c.face_down = hidden;
        c.instance_id = Some(p.anchor());
        c
    }
    fn scene(&self, who: Option<usize>, menus: &[Menu]) -> UiDirective {
        let menu = |key: &str| menus.iter().find(|m| m.key == key);
        let mut zones = Vec::new();
        let seats = self
            .mages
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut badges = Vec::new();
                if self.stage != Stage::Setup && i == self.starter {
                    badges.push(TableBadge {
                        label: "先手".into(),
                        tone: BadgeTone::Accent,
                    });
                }
                if m.passed {
                    badges.push(TableBadge {
                        label: "已放弃".into(),
                        tone: BadgeTone::Neutral,
                    });
                }
                let tickets = self.ticket_count(i);
                let shown = if let Some(outcome) = &self.outcome {
                    outcome.tickets[i]
                        .iter()
                        .map(|n| card(&format!("ticket_{n}"), format!("押注 {n} 号")))
                        .collect()
                } else {
                    (0..tickets)
                        .map(|_| {
                            let mut c = card("ticket_back", "已封存的押注票");
                            c.face_down = true;
                            c
                        })
                        .collect()
                };
                TableSeat {
                    actor_id: self.seats[i].actor_id.clone(),
                    status: format!("{} 金币 · {} 手牌", m.gold, m.hand.len()),
                    badges,
                    dimmed: m.passed && self.outcome.is_none(),
                    concealed: m.hand.len() as u32,
                    back_asset: Some("back".into()),
                    token_asset: Some("coin".into()),
                    shown,
                    tokens: None,
                }
            })
            .collect();
        if self.stage == Stage::Setup {
            if menu("mode").is_some() {
                let mut choices = Vec::new();
                for (key, title, desc) in [
                    (
                        "standard",
                        "标准规则",
                        "从零金币开始，受裁判禁止的咒语不能施放。",
                    ),
                    (
                        "bribe",
                        "违规 OK",
                        "每席起始两金币，每次可付两金币使用一张被禁的咒语。",
                    ),
                ] {
                    let mut c = card(&format!("mode_{key}"), title);
                    c.caption = Some(title.into());
                    c.detail = Some(desc.into());
                    c.pick = Some(pick("mode", "mode", json!(key)));
                    choices.push(c);
                }
                zones.push(zone("rules", TableSlot::Choices, "本局规则", choices));
            }
            return UiDirective::TableScene {
                center_note: None,
                seats,
                zones,
            };
        }

        let aim = menu("aim");
        let mut fighters = Vec::new();
        for (i, &f) in self.fighters.iter().enumerate() {
            let n = i as u8 + 1;
            let t = Target::Fighter(n);
            let line = self.display_line(n);
            let count = self
                .placed
                .iter()
                .filter(|p| p.hidden() && self.root_target(p) == t)
                .count();
            let mut c = card(f.def().key, self.target_label(t));
            c.instance_id = Some(format!("fighter-{n}"));
            let mark = if self.outcome.as_ref().is_some_and(|o| o.winner == Some(n)) {
                " · 胜"
            } else if self.outcome.is_some() {
                match line.ruling {
                    crate::cards::Ruling::Eject => " · 退场",
                    crate::cards::Ruling::Dispel => " · 解除",
                    _ => "",
                }
            } else {
                ""
            };
            c.caption = Some(format!("{n}号 {} · {}{mark}", f.def().name, line.strength));
            let spells = if self.outcome.is_none() {
                format!("暗咒 {count} 张")
            } else if line.revealed.is_empty() {
                "无附咒".into()
            } else {
                format!("亮牌：{}", line.revealed.join("、"))
            };
            c.detail = Some(format!(
                "印刷强度 {}，{}魔力 {}，奖金 {}，{spells}。{}",
                f.0,
                if self.outcome.is_some() { "" } else { "明面" },
                line.mana,
                line.prize,
                if f.undead() {
                    "不死族反转强度修正。"
                } else {
                    ""
                }
            ));
            for m in [menu("ticket"), aim]
                .into_iter()
                .flatten()
                .filter(|m| m.field == Some("fighter"))
            {
                if m.options.iter().any(|(v, _)| v == &json!(n)) {
                    c.pick = Some(pick(m.key, "fighter", json!(n)));
                }
            }
            fighters.push(c);
        }
        zones.push(zone(
            "arena",
            TableSlot::Choices,
            "竞技场 · 斗士与可见强度",
            fighters,
        ));
        if let Some(j) = self.judge {
            let mut c = card(j.card().0, j.card().1);
            c.instance_id = Some("arena-judge".into());
            c.caption = Some(j.detail(self.sample_class()));
            c.detail = Some(j.detail(self.sample_class()));
            if self.has_effect(Target::Judge, Effect::Confusion) {
                c.caption = Some("混乱 · 不作魔力裁定".into());
            }
            zones.push(zone("judge", TableSlot::Center, j.card().1, vec![c]));
        }
        let mut field = zone(
            "field",
            TableSlot::Pile,
            "在场咒语",
            self.placed.iter().map(|p| self.table_spell(p)).collect(),
        );
        if menu("cast").is_some() {
            field.drops = Some(vec![drop_card("cast", "施放所选咒语")]);
        }
        zones.push(field);
        let mut discard = zone(
            "discard",
            TableSlot::Pile,
            "公开弃牌",
            self.discard.iter().map(|&s| face(s)).collect(),
        );
        if menu("scout").is_some() {
            discard.drops = Some(vec![drop_card("scout", "弃牌查验斗士")]);
        }
        zones.push(discard);

        if let Some(m) = aim.filter(|m| matches!(m.field, Some("spell" | "swap"))) {
            let mut options = Vec::new();
            for (value, cmd) in &m.options {
                let Move::Aim(choice) = *cmd else { continue };
                let mut c = match choice {
                    Choice::At(Target::Spell(id)) => {
                        self.table_spell(self.attachment(id).expect("可选咒语"))
                    }
                    Choice::Swap(_, new) => {
                        let mut c = card(&format!("ticket_{new}"), choice.label(self));
                        c.caption = Some(c.alt.clone());
                        c
                    }
                    _ => continue,
                };
                c.instance_id = None;
                c.pick = Some(pick("aim", m.field.unwrap(), value.clone()));
                options.push(c);
            }
            zones.push(zone("aim-options", TableSlot::Choices, m.label, options));
        }
        if let Some(i) = who {
            let m = &self.mages[i];
            let hand = m
                .hand
                .iter()
                .map(|&held| {
                    let mut c = face(held.spell);
                    c.instance_id = Some(held.key());
                    c.caption = Some(held.spell.def().name.into());
                    if menu("scout").is_some() {
                        let mut p = pick("scout", "card_id", json!(held.key()));
                        p.await_drop = Some(true);
                        let hint = if !self.playable(held) {
                            "可弃掉此牌查验；当前不能施放。"
                        } else if self.cast_cost(held.spell) == Some(2) {
                            "施放需付 2 金币；也可弃牌查验。"
                        } else {
                            "点在场咒语区施放，或点弃牌堆查验。"
                        };
                        p.hint = Some(hint.into());
                        c.pick = Some(p);
                    } else if menu("discard").is_some() {
                        c.pick = Some(pick("discard", "card_id", json!(held.key())));
                    }
                    c
                })
                .collect();
            let label = if self.stage == Stage::Bet && !m.tickets.is_empty() {
                format!("我的手牌 · 已选 {}", ticket_text(&m.tickets))
            } else if let Stage::Aim { card, scout, .. } = self.stage
                && i == self.active
            {
                format!(
                    "{} · {}",
                    card.spell.def().name,
                    if scout {
                        "选择查验对象"
                    } else {
                        "选择目标"
                    }
                )
            } else {
                "我的咒语".into()
            };
            // 竞技场最多同时展示八张手牌和五名斗士。候选区支持折行，并保留每张牌的独立飞牌锚点。
            if !m.hand.is_empty() {
                zones.push(zone("hand", TableSlot::Choices, label, hand));
            }
        }
        UiDirective::TableScene {
            center_note: None,
            seats,
            zones,
        }
    }
    pub fn project(&self, v: &ViewerContext) -> ProjectedView {
        let who = self.viewer_seat(v);
        let menus = if who == Some(self.active) {
            self.menus()
        } else {
            vec![]
        };
        let mut ui = vec![self.scene(who, &menus)];
        let mut row = Vec::new();
        if self.stage != Stage::Setup {
            row.push(UiDirective::NamedSandboxPanel {
                panel_id: "arena".into(),
            });
            // 押注或查账时打开押注簿；进入施法后只收起此面板，裁判席继续跟踪同一名斗士。
            if self.stage == Stage::Bet || self.outcome.is_some() {
                row.push(UiDirective::NamedSandboxPanel {
                    panel_id: "wagers".into(),
                });
            }
        }
        if !menus.is_empty() {
            row.push(UiDirective::ActionBar);
        }
        if row.len() > 1 {
            ui.push(UiDirective::Row { children: row });
        } else {
            ui.extend(row);
        }
        if let Some(m) = menus.iter().find(|m| m.field == Some("target_id")) {
            ui.push(UiDirective::TargetSelector {
                action_type: m.key.into(),
                target_ids: m
                    .options
                    .iter()
                    .filter_map(|(v, _)| v.as_str().map(String::from))
                    .collect(),
                min_targets: 1,
                max_targets: 1,
                confirm: true,
            });
        }
        if who.is_some() || Self::privileged(v) {
            ui.push(UiDirective::SecretDrawer {
                entries: self.drawer(who),
                press_to_reveal: who.is_some(),
            });
        }
        let phase = self.phase();
        ProjectedView {
            room_id: self.room.clone(),
            viewer_id: v.viewer_id.clone(),
            phase: phase.name,
            phase_seq: 0,
            round_num: self.round,
            floor_mode: phase.floor_mode,
            active_speaker_id: phase.active_speaker_id,
            players: self.seats.clone(),
            public_state: self.public_state(),
            private_state: self.private_state(v),
            allowed_actions: menus.iter().map(Menu::allowed).collect(),
            ui_directives: ui,
        }
    }
    pub fn context(&self, v: &ViewerContext) -> Value {
        let who = self.viewer_seat(v);
        let hand: Vec<_> = who
            .into_iter()
            .flat_map(|i| &self.mages[i].hand)
            .map(|c| json!({"card_id":c.key(),"name":c.spell.def().name,"rule":c.spell.detail()}))
            .collect();
        let known:Vec<_>=who.into_iter().flat_map(|i|self.placed.iter().filter(move |p|p.hidden()&&p.known(i)))
            .map(|p|json!({"place":p.serial,"on":self.target_label(p.target),"name":p.spell.def().name,"rule":p.spell.detail()})).collect();
        json!({"viewer_id":v.viewer_id,"players":self.seats,"round_num":self.round,"phase":self.stage.key(),
            "public_state":self.public_state(),"private_state":self.private_state(v),"hand_guide":hand,"known_guide":known})
    }
}
