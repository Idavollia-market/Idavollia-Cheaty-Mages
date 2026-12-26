//! 《诈赌巫师》原版结算、完整回合和分席信息隔离的回归测试。

use super::*;
use crate::{
    cards::{Class, Fighter, Judge, Ruling, SPELLS, Spell},
    state::{Held, Stage, Target},
};
use serde_json::{Value, json};

struct Seed(u64);
impl PluginRng for Seed {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        self.0 ^ (self.0 >> 27)
    }
}

fn players(n: u32) -> Vec<RoomPlayer> {
    (1..=n)
        .map(|seat_no| RoomPlayer {
            id: format!("p{seat_no}"),
            player_type: PlayerType::LocalHuman,
            seat_no,
            display_name: format!("{seat_no}号巫师"),
        })
        .collect()
}
fn init(roster: Vec<RoomPlayer>) -> Result<PluginState, AbiError> {
    Ok(CheatyMages
        .init_game(
            InitGameInput {
                room_id: "arena".into(),
                config: json!({}),
                players: roster,
                rng_seed: 3,
            },
            &mut Seed(3),
        )?
        .state)
}
fn viewer(id: &str, access: ViewerAccess) -> ViewerContext {
    ViewerContext {
        viewer_id: id.into(),
        access,
        role_id: None,
        team_id: None,
    }
}
fn spell(key: &str) -> Spell {
    Spell(SPELLS.iter().position(|s| s.key == key).unwrap() as u8)
}
fn give(board: &mut Board, seat: usize, key: &str) -> Held {
    let held = Held {
        id: board.next_card,
        spell: spell(key),
    };
    board.next_card += 1;
    board.mages[seat].hand.push(held);
    held
}
fn arena() -> Board {
    let seats = players(3).into_iter().map(|p| PlayerSeatView {
        actor_id: p.id, seat_no: p.seat_no, display_name: p.display_name,
    }).collect();
    let mut board = Board::new("arena".into(), seats);
    board.fighters = (1..=5).map(Fighter).collect();
    board.bench = (6..=10).map(Fighter).collect();
    board.stage = Stage::Play;
    board.judge = Some(Judge::Dreamer);
    for seat in 0..3 {
        give(&mut board, seat, "arrow");
    }
    board
}
fn action(key: &str, payload: Value) -> GameAction {
    GameAction {
        action_type: key.into(),
        payload,
        client_req_id: None,
        expected_phase_seq: None,
    }
}
fn play(board: &mut Board, key: &str, payload: Value) -> Vec<NewEvent> {
    let cmd = board
        .parse(&board.seats[board.active].actor_id, &action(key, payload))
        .unwrap();
    let mut events = vec![];
    board.apply(cmd, &mut Seed(7), &mut events);
    events
}
fn prepare(board: &mut Board, key: &str) -> Held {
    let held = give(board, board.active, key);
    play(board, "cast", json!({"card_id":held.key()}));
    held
}
fn visible_steps(events: &[NewEvent], v: &ViewerContext) -> Vec<GameEvent> {
    events
        .iter()
        .enumerate()
        .filter(|(_, e)| match &e.visibility {
            VisibilityScope::Public => true,
            VisibilityScope::Players { targets } => {
                v.access == ViewerAccess::Player && targets.contains(&v.viewer_id)
            }
            _ => false,
        })
        .map(|(i, e)| GameEvent {
            seq: i as u64 + 1,
            event_type: e.event_type.clone(),
            actor_id: e.actor_id.clone(),
            payload: e.payload.clone(),
            visibility: e.visibility.clone(),
            created_at_ms: 0,
        })
        .collect()
}

#[test]
fn seats_and_components_match_the_box() {
    for n in [2, 7] {
        assert!(init(players(n)).is_err());
    }
    let mut roster = players(4);
    roster[3].player_type = PlayerType::Gm;
    roster.reverse();
    let b = Board::decode(init(roster).unwrap().data).unwrap();
    assert_eq!(
        b.seats.iter().map(|s| s.seat_no).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    for invalid in 0..4 {
        let mut roster = players(3);
        match invalid {
            0 => roster[1].seat_no = 0,
            1 => roster[1].seat_no = 1,
            2 => roster[1].id = "p1".into(),
            _ => roster[1].display_name = " ".into(),
        }
        assert!(init(roster).is_err());
    }
    let deck = Spell::deck();
    assert_eq!((SPELLS.len(), deck.len(), Judge::ALL.len()), (35, 72, 8));
    for (idx, def) in SPELLS.iter().enumerate() {
        assert_eq!(
            deck.iter().filter(|s| usize::from(s.0) == idx).count(),
            usize::from(def.copies)
        );
    }
}

#[test]
fn deterministic_fallback_completes_each_player_count_in_both_modes() {
    fn game(n: u32, bribe: bool, seed: u64) -> (Value, u64) {
        let mut rng = Seed(seed);
        let out = CheatyMages.init_game(InitGameInput {
            room_id: "arena".into(), config: json!({"bribe":bribe}), players: players(n), rng_seed: seed,
        }, &mut rng).unwrap();
        let mut b = Board::decode(out.state.data).unwrap();
        let mut events = out.events;
        assert_eq!(
            b.mages[0].hand.len(),
            match n {
                3 | 4 => 8,
                5 => 6,
                _ => 5,
            }
        );
        assert!(b.mages.iter().all(|m| m.gold == if bribe { 2 } else { 0 }));
        for _ in 0..140 {
            let count = b.stock.len()
                + b.discard.len()
                + b.placed.len()
                + b.mages.iter().map(|m| m.hand.len()).sum::<usize>();
            assert_eq!(count, 72);
            let id = &b.seats[b.active].actor_id;
            let Some(a) = b.fallback(id) else {
                assert_eq!((b.stage, b.round), (Stage::Over, 3));
                assert!(b.victory().is_some());
                return (b.encode().unwrap(), rng.0);
            };
            let cmd = b.parse(id, &a).unwrap();
            b.apply(cmd, &mut rng, &mut events);
        }
        panic!("兜底未在三场后结束");
    }
    for n in 3..=6 {
        for mode in [false, true] {
            assert_eq!(game(n, mode, 83), game(n, mode, 83));
        }
    }
}

#[test]
fn judges_apply_printed_limits_and_independent_cast_bans() {
    use Ruling::{Dispel, Eject, None as Clear};
    for (judge, sample, limit, ruling) in [
        (Judge::Severe, None, 10, Eject),
        (Judge::Opportunist, None, 10, Dispel),
        (Judge::Cool, None, 12, Dispel),
        (Judge::Devious, None, 12, Dispel),
        (Judge::Cheerful, None, 15, Dispel),
        (Judge::Showoff, None, 15, Eject),
        (Judge::Fickle, Some(Class::Direct), 10, Eject),
        (Judge::Fickle, Some(Class::Enchant), 15, Dispel),
        (Judge::Fickle, Some(Class::Support), 5, Dispel),
    ] {
        assert_eq!(judge.rule(sample, limit), Clear);
        assert_eq!(judge.rule(sample, limit + 1), ruling);
    }
    assert_eq!(Judge::Showoff.rule(None, 4), Dispel);
    assert_eq!(Judge::Showoff.rule(None, 5), Clear);
    assert_eq!(Judge::Dreamer.rule(None, 70), Clear);
    let mut b = arena();
    b.judge = Some(Judge::Severe);
    b.bribe = true;
    b.mages[0].gold = 2;
    assert_eq!(b.cast_cost(spell("reflect")), Some(2));
    prepare(&mut b, "reflect");
    play(&mut b, "cancel", json!({}));
    assert_eq!(b.mages[0].gold, 2);
    let id = b.mages[0].hand.last().unwrap().key();
    play(&mut b, "cast", json!({"card_id":id}));
    play(&mut b, "aim", json!({"fighter":1}));
    assert_eq!(b.mages[0].gold, 0);
    assert_eq!(b.cast_cost(spell("gate")), None);
    prepare(&mut b, "invisible");
    b.active = 1;
    assert_eq!(b.cast_cost(spell("gate")), Some(0));
    b.judges = vec![Judge::Fickle];
    b.stock = vec![spell("giant")];
    prepare(&mut b, "gate");
    assert_eq!(
        (b.judge, b.sample_class()),
        (Some(Judge::Fickle), Some(Class::Enchant))
    );
    assert!(b.discard.contains(&spell("giant")));
    let j = b
        .project(&viewer("guest", ViewerAccess::Spectator))
        .public_state["judge"]
        .clone();
    assert_eq!(j["sample_class"], "赋予");
    assert!(!j.to_string().contains("巨大化"));
}

#[test]
fn single_arena_keeps_standard_actions_available() {
    let mut b = arena();
    b.stage = Stage::Bet;
    let player = viewer("p1", ViewerAccess::Player);
    let spectator = viewer("guest", ViewerAccess::Spectator);
    let panel = layout(
        item(StageComponent::NamedSandboxPanel {
            panel_id: "arena".into(),
        })
        .height(vh(90)),
    );
    for (who, acts) in [(&player, true), (&spectator, false)] {
        let view = b.project(who);
        assert_eq!(view.ui_directives[0], panel);
        assert_eq!(
            serde_json::to_value(&view.ui_directives[0]).unwrap(),
            json!({
                "component": "layout",
                "root": {
                    "kind": "item",
                    "height": {"vh": 90},
                    "content": { "component": "sandbox_panel", "panel_id": "arena" }
                }
            })
        );
        assert_eq!(view.public_state["arena"].as_array().unwrap().len(), 5);
        assert_eq!(view.public_state["arena"][0]["asset_id"], b.fighters[0].def().key);
        assert_eq!(view.public_state["judge"]["asset_id"], b.judge.unwrap().card().0);
        assert_eq!(!view.allowed_actions.is_empty(), acts);
        if acts {
            let hand = &view.private_state["hand"][0];
            let UiDirective::SecretDrawer { entries, .. } = &view.ui_directives[1] else {
                panic!("缺少本席底牌");
            };
            assert_eq!(entries[0].asset_id.as_deref(), Some("arrow"));
            assert_eq!(entries[0].content, b.mages[0].hand[0].spell.detail());
            assert_eq!(hand["card_id"], b.mages[0].hand[0].key());
            let cmd = action("ticket", json!({"fighter":view.public_state["arena"][0]["number"]}));
            assert!(b.parse("p1", &cmd).is_ok());
        } else {
            assert_eq!(view.private_state, json!({}));
        }
    }

    for n in [1, 2, 3] {
        play(&mut b, "ticket", json!({"fighter":n}));
        play(&mut b, "seal_bet", json!({}));
    }
    assert_eq!(b.stage, Stage::Play);
    assert_eq!(b.project(&spectator).ui_directives, [panel.clone()]);
    assert_eq!(
        b.project(&player).ui_directives[0],
        panel
    );

    let hidden = b.attach(spell("giant"), Target::Fighter(2));
    b.attach(spell("copy"), Target::Spell(hidden));
    let spells = &b.project(&spectator).public_state["spells"];
    assert_eq!(spells[0]["fighter"], 2);
    assert_eq!(spells[0]["name"], Value::Null);
    assert_eq!(spells[1]["fighter"], 2);
    b.finish_round(&mut vec![]);
    let result = b.project(&spectator);
    assert_eq!(
        result.public_state["round_result"]["tickets"],
        json!([[1], [2], [3]])
    );
    assert_eq!(
        result.ui_directives[0],
        panel
    );
}

#[test]
fn aim_labels_preserve_private_choices_without_a_standard_table() {
    let mut b = arena();
    let me = viewer("p1", ViewerAccess::Player);
    // 由另一席放置暗咒，施放解咒的玩家尚未查验它。
    b.active = 1;
    let hidden = b.attach(spell("giant"), Target::Fighter(2));
    b.active = 0;
    prepare(&mut b, "dispel");
    let view = b.project(&me);
    let choice = &view.allowed_actions[0].payload_schema["properties"]["spell"]["oneOf"][0];
    assert_eq!(choice["const"], hidden);
    assert!(choice["title"].as_str().unwrap().contains("暗置赋予"));
    assert!(!serde_json::to_string(&view).unwrap().contains("巨大化"));
    play(&mut b, "cancel", json!({}));
    b.mages[0].tickets = vec![3];
    prepare(&mut b, "forgery");
    let view = b.project(&me);
    let swap = &view.allowed_actions[0].payload_schema["properties"]["swap"]["oneOf"][0];
    assert_eq!(swap, &json!({"const":"3>1","title":"撤回 3 号票，改押 1 号"}));
    assert!(!serde_json::to_string(&b.project(&viewer("p2", ViewerAccess::Player))).unwrap().contains("3>1"));
    play(&mut b, "cancel", json!({}));
    prepare(&mut b, "amnesia");
    let view = b.project(&me);
    assert_eq!(
        view.ui_directives.iter().filter(|d| matches!(d, UiDirective::Layout { .. })).count(),
        1
    );
    let targets = view.allowed_actions[0].payload_schema["properties"]["target_id"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(targets[0], json!({"const": "p1", "title": "1号巫师"}));
    assert_eq!(targets[1], json!({"const": "p2", "title": "2号巫师"}));
    assert_eq!(targets[2], json!({"const": "p3", "title": "3号巫师"}));
    let mut bet_board = arena();
    bet_board.stage = Stage::Bet;
    let bet_view = bet_board.project(&me);
    let ticket_action = bet_view
        .allowed_actions
        .iter()
        .find(|a| a.action_type == "ticket")
        .unwrap();
    let fighter_opts = ticket_action.payload_schema["properties"]["fighter"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(fighter_opts.len(), 5);
    assert_eq!(fighter_opts[0]["const"], 1);
    assert!(fighter_opts[0]["title"].as_str().unwrap().starts_with("1号 "));
}

#[test]
fn bets_stay_private_until_scoring_and_forgery_preserves_count() {
    let mut b = arena();
    b.stage = Stage::Bet;
    play(&mut b, "ticket", json!({"fighter":3}));
    assert!(
        b.parse("p1", &action("ticket", json!({"fighter":3})))
            .is_err()
    );
    assert!(b.parse("p2", &action("seal_bet", json!({}))).is_err());
    play(&mut b, "undo_ticket", json!({}));
    play(&mut b, "ticket", json!({"fighter":5}));
    let guest = viewer("guest", ViewerAccess::Spectator);
    assert_eq!(
        b.project(&guest).public_state["mages"][0]["ticket_count"],
        0
    );
    play(&mut b, "seal_bet", json!({}));
    assert_eq!(
        b.project(&guest).public_state["mages"][0]["ticket_count"],
        1
    );
    for n in [1, 3, 5] {
        play(&mut b, "ticket", json!({"fighter":n}));
    }
    play(&mut b, "ticket", json!({"fighter":3}));
    play(&mut b, "seal_bet", json!({}));
    assert_eq!((b.stage, b.active), (Stage::Play, 0));
    prepare(&mut b, "forgery");
    let events = play(&mut b, "aim", json!({"swap":"5>3"}));
    assert_eq!(b.mages[0].tickets, [3]);
    assert!(
        visible_steps(&events, &guest)
            .iter()
            .all(|e| e.payload.get("new").is_none() && e.payload.get("old").is_none())
    );
    assert!(b.project(&guest).public_state.get("round_result").is_none());
    assert!(b.project(&guest).public_state["mages"][0]["hand_count"].is_number());
    assert_eq!(b.project(&guest).private_state, json!({}));
    assert_eq!(
        b.project(&viewer("p1", ViewerAccess::Player)).private_state["tickets"],
        json!([3])
    );
}

#[test]
fn copied_undead_modifiers_prizes_ties_and_refill_timing() {
    let mut b = arena();
    let id = b.attach(spell("fireball"), Target::Fighter(3));
    b.attach(spell("copy"), Target::Spell(id));
    b.attach(spell("underdog"), Target::Fighter(3));
    let line = b.score_line(3, true);
    assert_eq!((line.strength, line.mana, line.prize), (11, 4, 14));
    b.remove_spell(id);
    assert!(!b.placed.iter().any(|p| p.target == Target::Spell(id)));
    // 骷髅强度 3 + 2 = 5，与印刷强度为 5 的鬼魂同强度，鬼魂获胜。
    b.attach(spell("arrow"), Target::Fighter(3));
    b.mages[0].tickets = vec![5];
    b.mages[1].tickets = vec![1, 5];
    b.mages[2].tickets = vec![1, 2, 5];
    b.finish_round(&mut vec![]);
    let result = b.outcome.as_ref().unwrap();
    assert_eq!(
        (result.winner, result.gains.clone()),
        (Some(5), vec![10, 5, 3])
    );
    let mut b = arena();
    b.judge = Some(Judge::Opportunist);
    let attached = b.attach(spell("giant"), Target::Fighter(1));
    b.attach(spell("copy"), Target::Spell(attached));
    b.attach(spell("fireball"), Target::Fighter(1));
    b.finish_round(&mut vec![]);
    let line = &b.outcome.as_ref().unwrap().lines[0];
    assert_eq!(
        (line.ruling, line.mana, line.strength),
        (Ruling::Dispel, 11, 1)
    );
    assert!(b.placed.is_empty());
    assert_eq!(line.revealed, ["巨大化（复制）", "火球"]);
    assert_eq!(b.discard.len(), 3);
    play(&mut b, "continue", json!({}));
    play(&mut b, "draw", json!({}));
    assert_eq!(b.mages[0].hand.len(), 4);
}

#[test]
fn cancelled_round_repeats_and_final_tie_uses_remaining_hand() {
    let mut b = arena();
    b.round = 3;
    b.judge = Some(Judge::Severe);
    for n in 1..=5 {
        b.attach(spell("giant"), Target::Fighter(n));
        b.attach(spell("fireball"), Target::Fighter(n));
    }
    b.finish_round(&mut vec![]);
    assert_eq!(b.outcome.as_ref().unwrap().winner, None);
    assert_eq!(b.stage, Stage::Result);
    play(&mut b, "continue", json!({}));
    for _ in 0..3 {
        play(&mut b, "draw", json!({}));
    }
    assert_eq!((b.round, b.stage), (3, Stage::Bet));
    b.mages[0].gold = 8;
    b.mages[1].gold = 8;
    b.mages[2].gold = 7;
    b.stage = Stage::Over;
    b.mages[1].hand.clear();
    assert_eq!(b.victory().unwrap().winner_ids, ["p1"]);
    b.mages[0].hand.clear();
    assert_eq!(b.victory().unwrap().winner_ids, ["p1", "p2"]);
}

#[test]
fn supports_respect_reflection_move_chains_and_target_departure() {
    let mut b = arena();
    let giant = b.attach(spell("giant"), Target::Fighter(1));
    let mirror = b.attach(spell("reflect"), Target::Fighter(1));
    let hidden = prepare(&mut b, "transfer");
    assert!(
        b.parse("p1", &action("aim", json!({"spell":giant})))
            .is_err()
    );
    play(&mut b, "aim", json!({"spell":mirror}));
    assert!(b.mages[0].hand.contains(&hidden));
    play(&mut b, "aim", json!({"fighter":2}));
    assert!(b.has_effect(Target::Fighter(2), crate::cards::Effect::Reflect));
    prepare(&mut b, "copy");
    play(&mut b, "aim", json!({"spell":giant}));
    prepare(&mut b, "dispel");
    play(&mut b, "aim", json!({"spell":giant}));
    assert_eq!(b.placed.len(), 1);
    for _ in 0..6 {
        b.attach(spell("strengthen"), Target::Fighter(3));
    }
    prepare(&mut b, "ward");
    for n in [2, 3] {
        assert!(b.parse("p1", &action("aim", json!({"fighter":n}))).is_err());
    }
    b.attach(spell("might"), Target::Fighter(4));
    play(&mut b, "aim", json!({"fighter":4}));
    assert!(!b.placed.iter().any(|p| p.target == Target::Fighter(4)));
    b.judge = Some(Judge::Opportunist);
    prepare(&mut b, "confuse");
    assert_eq!(b.score_line(3, true).ruling, Ruling::None);
    b.judges = vec![Judge::Severe];
    prepare(&mut b, "gate");
    assert_eq!(b.score_line(3, true).ruling, Ruling::Eject);
    assert!(b.discard.contains(&spell("confuse")));
}

#[test]
fn replacement_draw_and_forced_discard_keep_turn_order() {
    let mut b = arena();
    let attached = b.attach(spell("might"), Target::Fighter(2));
    b.mages[0].tickets = vec![2];
    prepare(&mut b, "morph");
    play(&mut b, "aim", json!({"fighter":2}));
    assert_eq!(b.fighter(2), Fighter(10));
    assert_eq!(b.mages[0].tickets, [2]);
    assert!(b.attachment(attached).is_some());
    b.stock = vec![spell("inspire")];
    let n = b.mages[1].hand.len();
    prepare(&mut b, "recall");
    assert_eq!(b.mages[1].hand.len(), n + 1);
    assert_eq!(b.mages[1].hand.last().unwrap().spell, spell("inspire"));
    b.mages[0].passed = true;
    prepare(&mut b, "amnesia");
    play(&mut b, "aim", json!({"target_id":"p1"}));
    assert_eq!((b.active, b.stage), (0, Stage::Forget { caster: 2 }));
    let id = b.mages[0].hand[0].key();
    play(&mut b, "discard", json!({"card_id":id}));
    assert_eq!((b.active, b.stage), (1, Stage::Play));
    assert!(b.mages[0].passed);
}

#[test]
fn face_down_cast_and_private_scout_survive_projection_and_replay() {
    let mut b = arena();
    let own = viewer("p1", ViewerAccess::Player);
    let scout = viewer("p2", ViewerAccess::Player);
    let other = viewer("p3", ViewerAccess::Player);
    let guest = viewer("guest", ViewerAccess::Spectator);
    let held = prepare(&mut b, "giant");
    let events = play(&mut b, "aim", json!({"fighter":2}));
    for v in [&own, &other, &guest] {
        let pres = presentation::from_events(v, &visible_steps(&events, v)).unwrap();
        let cue = &pres.cues[0];
        assert_eq!(cue.face, Some(CardFace::Down));
        assert_eq!(
            cue.from,
            Some(if v.viewer_id == "p1" {
                BoardAnchor::instance(held.key())
            } else {
                BoardAnchor::seat("p1")
            })
        );
        assert_eq!(cue.to, Some(BoardAnchor::instance("fighter-2")));
        let serialized = serde_json::to_string(&pres).unwrap();
        assert!(!serialized.contains("giant"));
        if v.viewer_id != "p1" {
            for text in [serialized, serde_json::to_string(&b.project(v)).unwrap()] {
                assert!(!text.contains(&held.key()) && !text.contains("巨大化"));
            }
        }
    }
    let public = b.project(&guest);
    assert!(public.allowed_actions.is_empty());
    assert!(
        !public
            .ui_directives
            .iter()
            .any(|d| matches!(d, UiDirective::SecretDrawer { .. }))
    );
    assert_eq!(public.public_state["arena"][1]["visible_strength"], 2);
    let cost = b.mages[1].hand[0];
    play(&mut b, "scout", json!({"card_id":cost.key()}));
    let events = play(&mut b, "aim", json!({"fighter":2}));
    for v in [&scout, &other, &guest] {
        let pres = presentation::from_events(v, &visible_steps(&events, v)).unwrap();
        assert_eq!(
            pres.cues
                .iter()
                .any(|c| c.kind == MotionKind::Peek && c.face == Some(CardFace::Up)),
            v.viewer_id == "p2"
        );
        let view = b.project(v);
        let text = serde_json::to_string(&view).unwrap();
        assert_eq!(text.contains("巨大化"), v.viewer_id == "p2");
        assert_eq!(
            view.private_state["known_spells"]
                .as_array()
                .is_some_and(|ks| ks.iter().any(|k| k["kind"] == spell("giant").0)),
            v.viewer_id == "p2"
        );
        assert!(view.public_state["spells"][0].get("name").is_none());
    }
    let gm = b.project(&viewer("gm", ViewerAccess::GameMaster));
    assert!(gm.allowed_actions.is_empty());
    assert_eq!(gm.private_state["field"][0]["kind"], spell("giant").0);
    let replay = b.project(&viewer("archive", ViewerAccess::AuthorizedReplay));
    assert!(replay.allowed_actions.is_empty());
    assert_eq!(replay.private_state["field"][0]["kind"], spell("giant").0);
}

#[test]
fn malformed_and_foreign_actions_leave_state_intact() {
    let mut b = arena();
    let original = b.encode().unwrap();
    let foreign = b.mages[2].hand[0].key();
    for a in [
        action("cast", json!({"card_id":foreign})),
        action("cast", json!({"card_id":3})),
        action("pass", json!({"actor":"p2"})),
        action("aim", json!({"fighter":6})),
        action("scout", Value::Null),
    ] {
        assert!(b.parse("p1", &a).is_err());
    }
    assert_eq!(b.encode().unwrap(), original);
    let c = b.mages[0].hand[0];
    play(&mut b, "cast", json!({"card_id":c.key()}));
    play(&mut b, "cancel", json!({}));
    assert_eq!(b.encode().unwrap(), original);
}

#[test]
fn fickle_discard_can_be_redrawn_without_changing_judgement() {
    let mut b = arena();
    let mut rng = Seed(42);
    b.judges = vec![Judge::Dreamer, Judge::Fickle];
    b.stock = vec![spell("fireball")];
    b.change_judge(&mut rng);
    assert_eq!(b.discard, [spell("fireball")]);
    assert_eq!(b.project(&viewer("guest", ViewerAccess::Spectator)).public_state["discards"], json!(["火球"]));
    b.draw_hand(0, 1, &mut rng, &mut vec![]);
    assert_eq!(b.mages[0].hand.last().unwrap().spell, spell("fireball"));
    assert_eq!(b.sample_class(), Some(Class::Direct));
    b.change_judge(&mut rng);
    assert_eq!(b.sample_class(), None);
    assert!(b.discard.is_empty());
}

#[test]
fn fee_is_private_and_only_spent_when_cast_resolves() {
    let mut b = arena();
    b.judge = Some(Judge::Cool);
    b.bribe = true;
    b.mages[0].gold = 2;
    let me = viewer("p1", ViewerAccess::Player);
    let hand = b.project(&me).private_state["hand"].clone();
    assert_eq!(hand[0]["fee"], 2);
    assert!(!b.project(&viewer("p2", ViewerAccess::Player)).private_state.to_string().contains("fee"));
    let card = json!({"card_id":hand[0]["card_id"]});
    play(&mut b, "cast", card.clone());
    assert_eq!(b.mages[0].gold, 2);
    play(&mut b, "cancel", json!({}));
    assert_eq!(b.mages[0].gold, 2);
    let mut scout = b.clone();
    play(&mut scout, "scout", card.clone());
    play(&mut scout, "aim", json!({"fighter":2}));
    assert_eq!(scout.mages[0].gold, 2);
    play(&mut b, "cast", card);
    let events = play(&mut b, "aim", json!({"fighter":2}));
    assert_eq!(events.iter().filter(|e| e.event_type == "fee_paid").count(), 1);
    assert_eq!(b.mages[0].gold, 0);
}

#[test]
fn panel_and_native_actions_can_finish_at_both_seat_limits() {
    for n in [3, 6] {
        let mut b = Board::decode(init(players(n)).unwrap().data).unwrap();
        // 六人连续查验时，选牌和选择目标各占一步，三场需要 128 步。
        for _ in 0..160 {
            if b.stage == Stage::Over { break; }
            let actor = b.seats[b.active].actor_id.clone();
            let v = b.project(&viewer(&actor, ViewerAccess::Player));
            assert!(matches!(
                v.ui_directives.first(),
                Some(UiDirective::Layout {
                    root: LayoutNode::Item {
                        content: StageComponent::NamedSandboxPanel { panel_id },
                        ..
                    }
                }) if panel_id == "arena"
            ));
            assert_eq!(
                v.ui_directives
                    .iter()
                    .filter(|d| matches!(d, UiDirective::Layout { .. }))
                    .count(),
                1
            );
            let has = |key: &str| v.allowed_actions.iter().any(|a| a.action_type == key);
            let hand = v.private_state["hand"].as_array();
            let entries = v.ui_directives.iter().find_map(|d| match d {
                UiDirective::SecretDrawer { entries, .. } => Some(entries),
                _ => None,
            }).unwrap();
            for (i, held) in b.mages[b.active].hand.iter().enumerate() {
                assert_eq!(hand.unwrap()[i]["card_id"], held.key());
                assert_eq!(entries[i].asset_id.as_deref(), Some(held.spell.def().key));
                assert_eq!(entries[i].label, held.spell.def().name);
            }
            let (kind, payload) = match b.stage {
                Stage::Bet if !has("seal_bet") => {
                    ("ticket", json!({"fighter":v.public_state["arena"][0]["number"]}))
                }
                Stage::Bet => ("seal_bet", json!({})),
                Stage::Play if has("scout") && hand.is_some_and(|cards| cards.len() > 4) => {
                    ("scout", json!({"card_id":hand.unwrap()[0]["card_id"]}))
                }
                Stage::Aim { .. } => ("aim", json!({"fighter":1})),
                Stage::Play => ("pass", json!({})),
                Stage::Result => ("continue", json!({})),
                Stage::Refill => ("draw", json!({})),
                _ => unreachable!(),
            };
            assert!(has(kind));
            play(&mut b, kind, payload);
        }
        assert_eq!(b.stage, Stage::Over);
    }
}


#[test]
fn forecasts_respect_hidden_spells_and_match_final_rulings() {
    let mut b = arena();
    b.judge = Some(Judge::Opportunist);
    b.active = 1;
    let hidden = b.attach(spell("giant"), Target::Fighter(3));
    b.attach(spell("copy"), Target::Spell(hidden));
    b.active = 0;
    prepare(&mut b, "fireball");
    let me = viewer("p1", ViewerAccess::Player);
    let spectator = viewer("guest", ViewerAccess::Spectator);
    let title = |v: &ProjectedView| {
        v.allowed_actions[0].payload_schema["properties"]["fighter"]["oneOf"][2]["title"]
            .as_str().unwrap().to_owned()
    };
    let before = b.project(&me);
    assert!(title(&before).contains("预计强度 7 魔力 1 奖金 7 · 未计 1 道暗咒"));
    let public = b.project(&spectator);
    b.placed[0].spell = spell("might");
    assert_eq!(b.project(&me), before);
    assert_eq!(b.project(&spectator), public);
    b.placed[0].known_by |= 1;
    assert!(title(&b.project(&me)).contains("预计强度 -3 魔力 5 奖金 7"));
    assert_eq!(b.project(&spectator), public);
    b.placed[0].spell = spell("giant");
    let known = b.project(&me);
    assert!(title(&known).contains("预计强度 3 魔力 11 奖金 7 · 解除"));
    let index = known.private_state["known_spells"][0]["drawer_index"].as_u64().unwrap();
    let UiDirective::SecretDrawer { entries, .. } = &known.ui_directives[1] else { panic!() };
    assert!(entries[index as usize].content.starts_with("巨大化"));
    assert_eq!(b.project(&spectator), public);
    let gm = b.project(&viewer("gm", ViewerAccess::GameMaster));
    assert!(gm.private_state["seats"][0]["known_spells"][0].get("drawer_index").is_none());
    b.judge = Some(Judge::Severe);
    assert!(title(&b.project(&me)).contains("退场"));
    b.attach(spell("confuse"), Target::Judge);
    let predicted = b.forecast(3, spell("fireball"));
    assert_eq!(predicted.ruling, Ruling::None);
    play(&mut b, "aim", json!({"fighter":3}));
    let actual = b.score_line(3, true);
    assert_eq!((predicted.strength, predicted.prize, predicted.mana),
               (actual.strength, actual.prize, actual.mana));
}

#[test]
fn cast_restrictions_scout_and_refill_are_seat_specific() {
    let mut b = arena();
    let me = viewer("p1", ViewerAccess::Player);
    b.judge = Some(Judge::Cool);
    give(&mut b, 0, "dispel");
    let hand = b.project(&me).private_state["hand"].clone();
    assert_eq!(hand[0]["forbidden"], true);
    assert_eq!(hand[1]["no_target"], true);
    b.bribe = true;
    assert_eq!(b.project(&me).private_state["hand"][0]["forbidden"], true);
    b.active = 1;
    b.attach(spell("giant"), Target::Fighter(1));
    b.active = 0;
    let card = b.mages[0].hand[0];
    play(&mut b, "scout", json!({"card_id":card.key()}));
    let v = b.project(&me);
    let options = &v.allowed_actions[0].payload_schema["properties"]["fighter"]["oneOf"];
    assert!(options[0]["title"].as_str().unwrap().contains("未知暗咒 1 道"));
    assert!(options[1]["title"].as_str().unwrap().contains("未知暗咒 0 道"));
    assert!(!serde_json::to_string(&v).unwrap().contains("巨大化"));
    play(&mut b, "aim", json!({"fighter":1}));
    assert_eq!(b.project(&me).private_state["known_spells"][0]["kind"], spell("giant").0);
    b.stage = Stage::Refill;
    assert!(b.project(&me).private_state.get("refill").is_none());
    let next = b.project(&viewer("p2", ViewerAccess::Player));
    assert_eq!(next.private_state["refill"], json!({"draw":4,"cap":8}));
    let mut large = Board::decode(init(players(6)).unwrap().data).unwrap();
    large.stage = Stage::Refill;
    large.active = 0;
    assert_eq!(large.project(&me).private_state["refill"], json!({"draw":3,"cap":6}));
}
