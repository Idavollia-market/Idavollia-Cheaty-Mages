//! 《诈赌巫师》无 WASI 插件入口。由宿主提供确定性随机源，规则按查看权限分别生成牌桌与桌面演出。

#![cfg_attr(not(test), no_std)]
extern crate alloc;
#[cfg(not(test))]
extern crate std;

mod actions;
mod cards;
mod effects;
mod presentation;
mod state;
#[cfg(test)]
mod tests;
mod view;

use alloc::{collections::BTreeSet, vec::Vec};
use plugin_sdk::{AtpPlugin, PluginRng, abi::*, export_plugin};
use state::Board;

/// 3 到 6 人的三场竞技场规则裁决器。
#[derive(Default)]
pub struct CheatyMages;

impl AtpPlugin for CheatyMages {
    fn init_game(
        &self,
        mut input: InitGameInput,
        rng: &mut impl PluginRng,
    ) -> Result<InitGameOutput, AbiError> {
        input.players.retain(|p| p.player_type != PlayerType::Gm);
        input.players.sort_by_key(|p| p.seat_no);
        let ids: BTreeSet<_> = input.players.iter().map(|p| &p.id).collect();
        if !(3..=6).contains(&input.players.len())
            || ids.len() != input.players.len()
            || input.players.iter().any(|p| {
                p.player_type == PlayerType::Npc
                    || p.seat_no == 0
                    || p.id.trim().is_empty()
                    || p.display_name.trim().is_empty()
            })
            || input
                .players
                .windows(2)
                .any(|w| w[0].seat_no == w[1].seat_no)
        {
            return Err(AbiError::new(
                "invalid_players",
                "需要 3 至 6 名有效玩家，席位标识与座号须唯一，昵称不能为空",
            ));
        }
        let seats: Vec<_> = input
            .players
            .into_iter()
            .map(|p| PlayerSeatView {
                actor_id: p.id,
                seat_no: p.seat_no,
                display_name: p.display_name,
            })
            .collect();
        let identities = seats
            .iter()
            .map(|s| {
                (
                    s.actor_id.clone(),
                    PlayerIdentity {
                        role_id: Some("mage".into()),
                        team_id: None,
                    },
                )
            })
            .collect();
        if !input.config.as_object().is_some_and(|fields| fields.keys().all(|key| key == "bribe")) {
            return Err(AbiError::new("invalid_config", "房间规则格式无效或含未知选项"));
        }
        let mut board = Board::new(input.room_id, seats);
        let bribe = input.config.get("bribe").map_or(Some(false), |v| v.as_bool())
            .ok_or_else(|| AbiError::new("invalid_config", "违规 OK 必须为开关"))?;
        let mut events = Vec::new();
        board.start(bribe, rng, &mut events);
        Ok(InitGameOutput {
            state: PluginState {
                data: board.encode()?,
                phase: board.phase(),
                identities,
            },
            events,
        })
    }
    fn project_view(&self, input: ProjectViewInput) -> Result<ProjectedView, AbiError> {
        Ok(Board::decode(input.state.data)?.project(&input.viewer))
    }
    fn project_presentation(
        &self,
        input: ProjectPresentationInput,
    ) -> Result<Option<Presentation>, AbiError> {
        Ok(presentation::from_events(&input.viewer, &input.step_events))
    }
    fn validate_action(&self, input: ValidateActionInput) -> Result<ValidationResult, AbiError> {
        Ok(
            match Board::decode(input.state)?.parse(&input.actor_id, &input.action) {
                Ok(_) => ValidationResult::Valid,
                Err(msg) => ValidationResult::Invalid {
                    code: "illegal_action".into(),
                    message: msg.into(),
                    hint: Some("请按当前牌桌的选项重新选择。".into()),
                },
            },
        )
    }
    fn apply_action(
        &self,
        input: ApplyActionInput,
        rng: &mut impl PluginRng,
    ) -> Result<ApplyActionOutput, AbiError> {
        let mut state = input.state;
        let mut board = Board::decode(state.data)?;
        let cmd = board
            .parse(&input.actor_id, &input.action)
            .map_err(|m| AbiError::new("illegal_action", m))?;
        let mut events = Vec::new();
        board.apply(cmd, rng, &mut events);
        let phase = board.phase();
        // 同一席位继续选票、选移转落点或弃牌时也更新序号，旧点选不能重复提交。
        let reenter_phase =
            phase.name == state.phase.name && phase.round_num == state.phase.round_num;
        state.phase = phase;
        state.data = board.encode()?;
        Ok(ApplyActionOutput {
            state,
            events,
            reenter_phase,
        })
    }
    fn check_victory(&self, input: CheckVictoryInput) -> Result<Option<VictoryResult>, AbiError> {
        Ok(Board::decode(input.state)?.victory())
    }
    fn get_fallback_action(
        &self,
        input: FallbackActionInput,
    ) -> Result<Option<GameAction>, AbiError> {
        Ok(Board::decode(input.state.data)?.fallback(&input.actor_id))
    }
}

export_plugin!(CheatyMages);
