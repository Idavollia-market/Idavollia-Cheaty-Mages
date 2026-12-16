//! 竞技场增量演出。暗置始终飞牌背，私人查验只消费已按查看者裁剪的事件。

use crate::cards::SPELLS;
use alloc::{format, string::String};
use plugin_sdk::{CueBuilder, PresentationBuilder, abi::*};

fn fly(
    viewer: &ViewerContext,
    events: &[GameEvent],
    actor: &str,
    asset: &str,
    label: &str,
    to: BoardAnchor,
    face: CardFace,
) -> CueBuilder {
    let own = viewer.access == ViewerAccess::Player && viewer.viewer_id == actor;
    let id = own
        .then(|| {
            events
                .iter()
                .find(|e| e.event_type == "scroll_spent" && e.actor_id.as_deref() == Some(actor))
        })
        .flatten()
        .and_then(|e| e.payload["card_id"].as_str());
    let (from, subject) = if let Some(id) = id {
        (
            BoardAnchor::instance(id),
            MotionSubject::instance(id, Some(asset.into()), Some(label.into())),
        )
    } else {
        (
            BoardAnchor::seat(actor),
            MotionSubject::asset(asset, Some(label.into())),
        )
    };
    CueBuilder::new(MotionKind::Move)
        .from(from)
        .to(to)
        .subject(subject)
        .face(face)
}

pub(crate) fn from_events(viewer: &ViewerContext, events: &[GameEvent]) -> Option<Presentation> {
    let id = format!("{}", events.last()?.seq);
    let mut batch = if events.iter().any(|e| e.event_type == "arena_result") {
        PresentationBuilder::queue(id)
    } else {
        PresentationBuilder::new(id)
    };
    for e in events {
        let p = &e.payload;
        let actor = e.actor_id.as_deref().unwrap_or("");
        match e.event_type.as_str() {
            "spell_landed" => {
                let to = serde_json::from_value(p["to"].clone()).ok()?;
                let down = p["down"].as_bool()?;
                let asset = if down { "back" } else { p["asset"].as_str()? };
                batch.push(fly(
                    viewer,
                    events,
                    actor,
                    asset,
                    p["label"].as_str()?,
                    to,
                    if down { CardFace::Down } else { CardFace::Up },
                ));
            }
            "support_played" | "scroll_discarded" | "scout" => {
                let asset = p["asset"].as_str().or_else(|| p["discard"].as_str())?;
                let label = p["name"].as_str().unwrap_or("弃牌查验");
                batch.push(fly(
                    viewer,
                    events,
                    actor,
                    asset,
                    label,
                    BoardAnchor::pile("discard"),
                    CardFace::Up,
                ));
                if let Some(n) = p["fighter"].as_u64() {
                    batch.push(
                        CueBuilder::new(MotionKind::Highlight)
                            .to(BoardAnchor::instance(format!("fighter-{n}"))),
                    );
                }
            }
            "scout_result"
                if viewer.access == ViewerAccess::Player && viewer.viewer_id == actor =>
            {
                let n = p["fighter"].as_u64()?;
                batch.next_group();
                if let Some(seen) = p["seen"].as_array() {
                    for s in seen {
                        let def = SPELLS.get(s["kind"].as_u64()? as usize)?;
                        batch.push(
                            CueBuilder::new(MotionKind::Peek)
                                .subject(MotionSubject::asset(def.key, Some(def.name.into())))
                                .from(BoardAnchor::instance(format!("fighter-{n}")))
                                .to(BoardAnchor::slot("secret_drawer"))
                                .face(CardFace::Up)
                                .hold_ms(600),
                        );
                    }
                }
            }
            "bet_sealed" => {
                batch.push(
                    CueBuilder::new(MotionKind::Badge)
                        .to(BoardAnchor::seat(actor))
                        .title("封存押注")
                        .result(format!("{} 张票", p["count"])),
                );
            }
            "spell_moved" => {
                let to = serde_json::from_value(p["to"].clone()).ok()?;
                batch.push(
                    CueBuilder::new(MotionKind::Highlight)
                        .to(to)
                        .title("魔法移转"),
                );
            }
            "arena_opened" => {
                batch.push(
                    CueBuilder::new(MotionKind::Phase)
                        .title(format!("第 {} 场开赛", p["round"]))
                        .to(BoardAnchor::zone("arena")),
                );
            }
            "arena_result" => {
                let result = &p["result"];
                batch
                    .push(
                        CueBuilder::new(MotionKind::Flip)
                            .to(BoardAnchor::zone("arena"))
                            .title("翻开所有暗咒")
                            .face(CardFace::Up),
                    )
                    .next_group();
                if let Some(n) = result["winner"].as_u64() {
                    batch
                        .push(
                            CueBuilder::new(MotionKind::Focus)
                                .to(BoardAnchor::instance(format!("fighter-{n}")))
                                .title("斗士胜出")
                                .detail(p["summary"].as_str().unwrap_or(""))
                                .hold_ms(750),
                        )
                        .next_group();
                }
                batch.push(
                    CueBuilder::new(MotionKind::Phase)
                        .title(if result["winner"].is_null() {
                            "全员退场 · 本场重赛"
                        } else {
                            "公开押注并分发奖金"
                        })
                        .detail(p["summary"].as_str().map(String::from).unwrap_or_default()),
                );
            }
            _ => {}
        }
    }
    batch.build()
}
