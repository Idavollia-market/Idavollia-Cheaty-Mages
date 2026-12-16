//! 诈赌巫师牌表。牌种、张数和数值来自中文存档的实物牌面，斗士按基础强度排列。

use alloc::{format, string::String, vec::Vec};
use serde::{Deserialize, Serialize};

/// 裁判按牌面类别限制施法，宣告赋予咒语时只公开类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Class {
    Direct,
    Enchant,
    Support,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Self::Direct => "直接",
            Self::Enchant => "赋予",
            Self::Support => "支援",
        }
    }
}

/// 咒语的结算能力；魔力与强度分开存储，以便裁判与不死族分别计算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Power(i16),
    Mana,
    Prize,
    Dispel,
    Recall,
    Amnesia,
    Forgery,
    Gate,
    Confusion,
    Invisible,
    Reflect,
    Ward,
    Morph,
    Transfer,
    CopySpell,
}

use Class::*;
use Effect::*;

#[derive(Clone, Copy)]
pub(crate) struct SpellDef {
    pub key: &'static str,
    pub name: &'static str,
    pub copies: u8,
    pub class: Class,
    pub mana: i16,
    pub taboo: bool,
    pub effect: Effect,
}

macro_rules! spell {
    ($key:literal, $name:literal, $copies:literal, $class:ident, $mana:expr, $taboo:literal, $effect:expr) => {
        SpellDef {
            key: $key,
            name: $name,
            copies: $copies,
            class: $class,
            mana: $mana,
            taboo: $taboo,
            effect: $effect,
        }
    };
}

/// 同版重复牌共用一份图像，牌库依照印刷数量构建。
pub(crate) const SPELLS: &[SpellDef] = &[
    spell!("fireball", "火球", 4, Direct, 1, false, Power(-4)),
    spell!("arrow", "魔力之箭", 4, Direct, 0, false, Power(-2)),
    spell!("might", "怪力", 4, Enchant, 4, false, Power(5)),
    spell!("heal", "治愈", 4, Direct, 0, false, Power(2)),
    spell!("recover", "恢复", 4, Direct, 1, false, Power(4)),
    spell!("weaken", "弱化", 4, Enchant, 2, false, Power(-3)),
    spell!("strengthen", "强化", 4, Enchant, 2, false, Power(3)),
    spell!("dispel", "解咒", 4, Support, 0, false, Dispel),
    spell!("frailty", "衰弱", 4, Enchant, 4, false, Power(-5)),
    spell!("amnesia", "记忆丧失", 2, Support, 0, false, Amnesia),
    spell!("seal", "魔力封印", 2, Enchant, -5, false, Mana),
    spell!("recall", "想起", 2, Support, 0, false, Recall),
    spell!("lightning", "雷击", 2, Direct, 3, false, Power(-3)),
    spell!("regenerate", "再生", 2, Direct, 3, false, Power(3)),
    spell!("underdog", "人气低落", 2, Enchant, 3, false, Prize),
    spell!("haste", "加速", 2, Enchant, 6, false, Power(4)),
    spell!("forgery", "伪造", 2, Support, 0, false, Forgery),
    spell!("amplify", "魔力增幅", 2, Enchant, 5, false, Mana),
    spell!("slow", "钝化", 2, Enchant, 6, false, Power(-4)),
    spell!("transfer", "魔法移转", 1, Support, 0, true, Transfer),
    spell!("ward", "魔法结界", 1, Support, 0, true, Ward),
    spell!("blizzard", "暴雪", 1, Direct, 4, false, Power(-6)),
    spell!("confuse", "混乱", 1, Support, 0, false, Confusion),
    spell!("gate", "次元之门", 1, Support, 0, false, Gate),
    spell!("copy", "复制", 1, Support, 0, false, CopySpell),
    spell!("vitality", "体力增幅", 1, Direct, 4, false, Power(6)),
    spell!("giant", "巨大化", 1, Enchant, 10, true, Power(12)),
    spell!("invisible", "透明化", 1, Support, 0, false, Invisible),
    spell!("morph", "变身", 1, Support, 0, true, Morph),
    spell!("meteor", "流行击", 1, Direct, 6, true, Power(-10)),
    spell!("paralyze", "麻痹", 1, Enchant, 8, false, Power(-8)),
    spell!("awaken", "能力觉醒", 1, Enchant, 8, false, Power(8)),
    spell!("reflect", "反射", 1, Support, 0, true, Reflect),
    spell!("inspire", "振奋", 1, Direct, 6, true, Power(10)),
    spell!("shrink", "缩小", 1, Enchant, 10, true, Power(-12)),
];

/// 牌种序号只用于权威状态与已获准的牌面，共享资源键不作为手牌实例号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Spell(pub u8);

impl Spell {
    pub fn def(self) -> &'static SpellDef {
        &SPELLS[self.0 as usize]
    }
    pub fn deck() -> Vec<Self> {
        SPELLS
            .iter()
            .enumerate()
            .flat_map(|(i, s)| core::iter::repeat_n(Self(i as u8), s.copies.into()))
            .collect()
    }

    pub fn detail(self) -> String {
        let s = self.def();
        let effect: String = match s.effect {
            Power(n) => format!("强度 {n:+}"),
            Mana => "只改变总魔力。".into(),
            Prize => "目标斗士的奖金翻倍。".into(),
            Dispel => "弃掉场上一道咒语，可解除持续咒语或反射。".into(),
            Recall => "从咒语牌库抽一张。".into(),
            Amnesia => "目标玩家自行选择并弃一张手牌。".into(),
            Forgery => "把自己一张已押票秘密换成另一张未押票。".into(),
            Gate => "弃掉当前裁判，立刻抽取新裁判。".into(),
            Confusion => "持续附于当前裁判，使其本场不作魔力裁定。".into(),
            Invisible => "持续附于自己，可忽视裁判的施法限制；本牌可突破支援禁令。".into(),
            Reflect => "持续附于斗士。反射保护斗士及其余附咒，反射自身仍可成为目标。".into(),
            Ward => "目标附咒不超过五张时，弃掉它们。无法对有反射的斗士使用。".into(),
            Morph => "抽一名新斗士替换目标，改用新斗士的强度、奖金与能力。".into(),
            Transfer => "将一道在场咒语移至同类目标。暗牌保持暗置，可移动反射。".into(),
            CopySpell => "持续附于一道咒语，使其效果翻倍，魔力值不变。".into(),
        };
        format!(
            "{}{} · 魔力 {} · {effect}",
            s.class.name(),
            if s.taboo { "／禁咒" } else { "" },
            s.mana
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FighterDef {
    pub key: &'static str,
    pub name: &'static str,
    pub prize: u32,
}

pub(crate) const FIGHTERS: [FighterDef; 10] = [
    FighterDef {
        key: "goblin",
        name: "哥布林",
        prize: 10,
    },
    FighterDef {
        key: "orc",
        name: "兽人",
        prize: 8,
    },
    FighterDef {
        key: "skeleton",
        name: "骷髅人",
        prize: 7,
    },
    FighterDef {
        key: "lizard",
        name: "蜥蜴人",
        prize: 6,
    },
    FighterDef {
        key: "ghost",
        name: "鬼魂",
        prize: 5,
    },
    FighterDef {
        key: "succubus",
        name: "魅魔",
        prize: 5,
    },
    FighterDef {
        key: "dark_elf",
        name: "黑暗妖精",
        prize: 4,
    },
    FighterDef {
        key: "minotaur",
        name: "牛头人",
        prize: 4,
    },
    FighterDef {
        key: "demon",
        name: "恶魔",
        prize: 3,
    },
    FighterDef {
        key: "dragon",
        name: "龙",
        prize: 3,
    },
];

/// 斗士序号以印刷强度为值（1 至 10）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fighter(pub u8);
impl Fighter {
    pub fn def(self) -> &'static FighterDef {
        &FIGHTERS[self.0 as usize - 1]
    }
    pub fn undead(self) -> bool {
        matches!(self.0, 3 | 5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Judge {
    Severe,
    Fickle,
    Opportunist,
    Showoff,
    Devious,
    Cool,
    Dreamer,
    Cheerful,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Ruling {
    None,
    Dispel,
    Eject,
}

impl Ruling {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "无裁定",
            Self::Dispel => "解除",
            Self::Eject => "退场",
        }
    }
}

impl Judge {
    pub const ALL: [Self; 8] = [
        Self::Severe,
        Self::Fickle,
        Self::Opportunist,
        Self::Showoff,
        Self::Devious,
        Self::Cool,
        Self::Dreamer,
        Self::Cheerful,
    ];
    pub fn card(self) -> (&'static str, &'static str) {
        match self {
            Self::Severe => ("severe", "严格的阿德斯"),
            Self::Fickle => ("fickle", "善变的芬莉露"),
            Self::Opportunist => ("opportunist", "投机的劳提"),
            Self::Showoff => ("showoff", "自大的理斯特"),
            Self::Devious => ("devious", "暧昧的摩丽雅"),
            Self::Cool => ("cool", "冷静的欧蕾尔"),
            Self::Dreamer => ("dreamer", "爱打瞌睡的泰德"),
            Self::Cheerful => ("cheerful", "爽朗的萨普"),
        }
    }
    pub fn forbids(self, s: &SpellDef) -> bool {
        match self {
            Self::Severe => s.taboo || s.class == Support,
            Self::Cheerful => s.taboo,
            Self::Devious => s.class == Support,
            Self::Cool => s.class == Direct,
            _ => false,
        }
    }
    /// 芬莉露出场时已翻定类别；欧蕾尔按中文实体牌的「解除」裁定。
    pub fn threshold(self, sample: Option<Class>) -> Option<(i16, Ruling)> {
        use Ruling::{Dispel, Eject};
        match self {
            Self::Severe => Some((10, Eject)),
            Self::Cheerful => Some((15, Dispel)),
            Self::Opportunist => Some((10, Dispel)),
            Self::Showoff => Some((15, Eject)),
            Self::Devious | Self::Cool => Some((12, Dispel)),
            Self::Dreamer => None,
            Self::Fickle => sample.map(|s| match s {
                Enchant => (15, Dispel),
                Direct => (10, Eject),
                Support => (5, Dispel),
            }),
        }
    }
    pub fn rule(self, sample: Option<Class>, mana: i16) -> Ruling {
        if self == Self::Showoff && mana <= 4 {
            return Ruling::Dispel;
        }
        self.threshold(sample)
            .filter(|(limit, _)| mana > *limit)
            .map_or(Ruling::None, |(_, r)| r)
    }
    pub fn detail(self, sample: Option<Class>) -> String {
        let threshold = self.threshold(sample).map_or_else(
            || "无魔力上限".into(),
            |(n, r)| format!("魔力超过 {n}：{}", r.name()),
        );
        let extra = match self {
            Self::Severe => "禁支援、禁咒",
            Self::Devious => "禁支援",
            Self::Cool => "禁直接",
            Self::Cheerful => "禁咒",
            Self::Showoff => "魔力不超过 4 也要解除",
            _ => "",
        };
        if self == Self::Fickle
            && let Some(class) = sample
        {
            return format!("翻出{}咒语，{threshold}", class.name());
        }
        if extra.is_empty() {
            threshold
        } else {
            format!("{threshold}；{extra}")
        }
    }
}
