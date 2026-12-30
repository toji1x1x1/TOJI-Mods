//! Native in-game Club & Street Flirting ("Rizz") System for Jason and Lucia.
//!
//! Jason flirts with women; Lucia (including Character-Swapped Mandy & Vicki) flirts with men.
//!
//! 100% native in-game integration (Keyboard+Mouse & Controller):
//! - Uses native interaction focus for live human `CPed`s (`is_flirt_target`) in Vice City clubs
//!   (`CInteriorProxy` archetype keys for Jack of Hearts, Delights Cabaret, NINE1NINE, The Vault,
//!   Doigt d'Or / VYB, Malibu Club, SS07 Strip Club, Shore Club & bars) and outdoors on the streets.
//! - Displays the game's native bottom-right `CUiPrompt` (`"Flirt"` / `"Flirt (Club)"`) via `prompt.rs`.
//! - Opens the game's native `FeedsRoot.ModalDialogFeed` 3-choice approach dialog (`native_ui.rs`):
//!   - **Smooth Line** (higher acceptance odds)
//!   - **Bold Invite Home** (riskier, harsher rejection if declined)
//!   - **Walk Away**
//! - Plays verified native in-game `anim.rpf` gestures (`gameplay@gestures@amb@jason@standing`,
//!   `gameplay@gestures@amb@female@common@standing`, `ambient@scenarios@stand@flirty@female_a@...`,
//!   `gameplay@gestures@amb@female@neutral@shouter@reacts@dismissive`) and verified `audio.rpf`
//!   `Schema 18` ambient speech (`GREET_FRIENDLY`, `GET_LOST`, `GENERIC_CURSE_HIGH`, `GENERIC_SHOCKED`).
//! - **On Acceptance**: hands the live target's `CPed*` directly to `bootycall::request_adopt_live_companion`
//!   with despawn protection + an auto-detected skin-tone nude profile, so they leave the club / street with
//!   the player, board the player's car natively, GPS-route to the nearest safehouse, and work with all VISF
//!   crib/furniture/car/wall intimacy scenes!
//! - **On Rejection**: the target isn't sold yet, so a short chat opens (`Chat`): each round they say something
//!   and the player picks one of two replies. The fitting reply raises their interest, the other lowers it;
//!   full interest is a yes, none left is a final no.
//! - **On a final no (or when the player leaves the chat)**: dismissive gesture + rejection speech line, the
//!   target's `entity_handle` goes on a 3-minute cooldown so they cannot be spammed, and they walk off.

use std::ffi::CStr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use bbc_mods::natives;

use crate::audio::{CTX_GENERIC_CURSE_HIGH, CTX_GENERIC_SHOCKED, CTX_GET_LOST, CTX_GREET_FRIENDLY};
use crate::focus;
use crate::math::{Vec3, joaat32};
use crate::native_ui::FlirtApproach;
use crate::rva::{
    ActiveProtagonist, DEFAULT_NAVMESH_FINAL_HEADING, REL_GROUP_TAXI_DRIVER, active_protagonist, is_in_uniform, ped_relationship_group_hash,
    set_ped_relationship_group_hash_locked, clear_ped_tasks_immediately_real_locked, clear_ped_tasks_real_locked,
    does_anim_dict_exist_locked, entity_handle, entity_to_ref16_locked, for_each_live_ped, set_ped_blocking_non_temp_events_locked,
    entity_world_pos, get_anim_clip_locked, get_interior_at_coords,
    has_anim_dict_loaded_locked, interior_proxy_info, is_cellphone_active, is_jason_ped, is_lucia_ped, is_mandy_ped,
    is_on_mission, is_ped_dead_or_dying, is_ped_female_human, is_ped_live, is_ped_male_human, local_player_ped, ped_current_vehicle,
    freeze_entity_locked, request_anim_dict_locked, task_follow_nav_mesh_to_coord_locked, task_scripted_anim_locked, task_turn_ped_to_face_entity_locked,
    entity_yaw, is_script_task_active_locked, task_stand_still_locked, task_wander_standard_locked,
};

// ============================================================================
// Verified the Xbox title Club & Bar `CInteriorProxy` Archetype Keys (`levels.rpf` / `common.rpf`)
// ============================================================================

const CLUB_INTERIORS: &[(u64, &str)] = &[
    (0xA759_5277_6FFE_DEE3, "Jack of Hearts"),   // Jack of Hearts live CInteriorProxy arch_key
    (0xCE36_ABD4_777C_722A, "Jack of Hearts"),   // NM19_CLB_1_BESPOKE metadata hash
    (0xCB58_FA30_4711_DF48, "Delights Cabaret"), // TW10_04_STP_1_GFA_BESPOKE
    (0x86D1_0D9D_9B90_027C, "Delights Cabaret"), // live CInteriorProxy arch_key (PR #73)
    (0xB72C_8E35_42D5_07EE, "NINE1NINE"),        // DN03B_CLB_1_GFA_BESPOKE
    (0x502E_30B4_2CAB_728D, "NINE1NINE"),        // live CInteriorProxy arch_key (PR #73)
    (0x9121_A41E_2241_A178, "The Vault"),        // DN02B_CLB_1_GFA_BESPOKE
    (0xD808_06E8_9B85_D648, "Doigt d'Or"),       // SB01_CLB_1_GFA_BESPOKE (VYB)
    (0xED8C_B42A_1496_9AC2, "Doigt d'Or"),       // SB01_CLB_1_GFB_BESPOKE (VYB)
    (0x24F6_09C7_F42C_B049, "Malibu Club"),      // INT_CLB_1_GFA_BESPOKE
    (0x5A92_3C16_08FC_EFB5, "Vice Strip Club"),  // SS07_STP_1_GFA_BESPOKE
    (0xD201_E42A_94E5_651A, "The Rusty Anchor"), // KY27B_BAR_1_GFA_BESPOKE
    (0x6B62_551D_63C5_D931, "Thirty Wolf"),      // LO_LKL04_BAR_1_GFA_BESPOKE
    (0x55ED_5E7D_9440_DA6C, "Jacob's Tavern"),   // NB_NRB01_BAR_1_GFA_BESPOKE
];

/// Verified Shore Club exterior/interior proximity fallback (`common.rpf@132000`).
const SHORE_CLUB_CENTER: Vec3 = Vec3::new(-386.07, 1044.62, 3.30);
const SHORE_CLUB_RADIUS_M: f32 = 32.0;

/// Verified `anim.rpf` gesture dicts & clips (all checked `ok=true` via `sixng_core::anim`).
const DICT_JASON_GESTURES: &str = "gameplay@gestures@amb@jason@standing";
const JASON_SMOOTH_CLIPS: &[(&str, &str)] = &[
    (DICT_JASON_GESTURES, "j_pos_greet_fronthigh_r_001"),
    (DICT_JASON_GESTURES, "j_pos_openarms_sidemid_lr_001"),
    (DICT_JASON_GESTURES, "j_pos_punct_frontmid_r_003"),
];
const JASON_BOLD_CLIPS: &[(&str, &str)] = &[
    (DICT_JASON_GESTURES, "j_pos_openarms_sidemid_lr_001"),
    (DICT_JASON_GESTURES, "j_pos_nod_002"),
    (DICT_JASON_GESTURES, "j_pos_wave_frontmid_r_001"),
];

const DICT_FEMALE_GESTURES: &str = "gameplay@gestures@amb@female@common@standing";
const DICT_FEMALE_DISMISS: &str = "gameplay@gestures@amb@female@neutral@shouter@reacts@dismissive";
const DICT_FEMALE_FLIRT_IDLE: &str = "ambient@scenarios@stand@flirty@female_a@average@idles@idle_lo";

/// Lucia's openers reuse the verified female gesture clips above.
const LUCIA_SMOOTH_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_GESTURES, "f_pos_greet_frontmid_r_001"),
    (DICT_FEMALE_GESTURES, "f_pos_laugh_frontmid_r_002"),
];
const LUCIA_BOLD_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_FLIRT_IDLE, "idle_b"),
    (DICT_FEMALE_GESTURES, "f_pos_greet_frontmid_r_001"),
];

// Men reuse the female dismissive clips; the game has no male equivalent.
const DICT_MALE_GESTURES: &str = "gameplay@gestures@amb@male@common@standing";

const MALE_ACCEPT_CLIPS: &[(&str, &str)] = &[(DICT_MALE_GESTURES, "m_pos_greet_frontmid_r_001")];
const MALE_REJECT_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_GESTURES, "f_neg_shrug_frontmid_lr_001"),
    (DICT_FEMALE_DISMISS, "dismiss_02"),
];

const FEMALE_ACCEPT_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_GESTURES, "f_pos_laugh_004"),
    (DICT_FEMALE_GESTURES, "f_pos_greet_frontmid_r_001"),
    (DICT_FEMALE_FLIRT_IDLE, "idle_b"),
    (DICT_FEMALE_GESTURES, "f_pos_laugh_frontmid_r_002"),
];
const FEMALE_REJECT_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_DISMISS, "dismiss_02"),
    (DICT_FEMALE_GESTURES, "f_neg_shrug_frontmid_lr_001"),
    (DICT_FEMALE_DISMISS, "dismiss_03"),
    (DICT_FEMALE_GESTURES, "f_mock_wave_fronthigh_lr_001"),
];
const CLUB_ACCEPT_TOASTS: &[&str] = &[
    "She's into you — she's leaving the club with you! Take her back to your place.",
    "Smooth work! She's following you out of the club — head to your car or crib.",
    "You charmed her right off the floor — lead her outside and take her home.",
];
const STREET_ACCEPT_TOASTS: &[&str] = &[
    "Smooth rizz! She's coming with you — take her back to your place (or find a quiet car/wall).",
    "She's all yours — lead her to your car and head back to your crib.",
    "Clean pickup! She's following you now — GPS set to your nearest safehouse.",
];
const CLUB_REJECT_TOASTS: &[&str] = &[
    "\"Not tonight, honey. Save the lines for someone else.\"",
    "She rolls her eyes and waves you off across the club floor.",
    "\"Nice try, big guy. I'm not leaving the club with you.\"",
    "Rejected! She laughs you off and turns back to the music.",
];
const STREET_REJECT_TOASTS: &[&str] = &[
    "\"Keep walking, pal. Not interested.\"",
    "She scoffs, shakes her head, and brushes right past you.",
    "\"Seriously? Try that line on someone else.\"",
    "Curved! She waves you off and keeps moving down the block.",
];
const BOLD_NOT_YET_TOASTS: &[&str] = &[
    "\"Wow. Try that again, slower.\"",
    "\"Straight to that? You'll have to do better.\"",
];
const NOT_YET_TOASTS: &[&str] = &[
    "\"Cute. But it's not going to be that easy.\"",
    "\"Hm. Not sold yet. What else you got?\"",
    "\"That line? Really? Okay, talk to me.\"",
];
const CHAT_RIGHT_TOASTS: &[&str] = &["She smiles. That landed.", "She laughs. Keep going.", "She steps a little closer."];
const CHAT_WRONG_TOASTS: &[&str] = &["She looks away. Wrong move.", "\"Uh... okay.\" That didn't land.", "She checks her phone. You're losing her."];

// Lucia's side: the man she flirts with.
const HIM_CLUB_ACCEPT_TOASTS: &[&str] = &[
    "He's into you — he's leaving the club with you! Take him back to your place.",
    "Smooth work! He's following you out of the club — head to your car or crib.",
    "You had him from the first look — lead him outside and take him home.",
];
const HIM_STREET_ACCEPT_TOASTS: &[&str] = &[
    "Smooth rizz! He's coming with you — take him back to your place (or find a quiet car/wall).",
    "He's all yours — lead him to your car and head back to your crib.",
    "Clean pickup! He's following you now — GPS set to your nearest safehouse.",
];
const HIM_CLUB_REJECT_TOASTS: &[&str] = &[
    "\"Not tonight, sweetheart. I'm here with my boys.\"",
    "He shakes his head and turns back to the bar.",
    "\"Nice try, mami. I'm not leaving the club with you.\"",
    "Rejected! He laughs it off and goes back to the music.",
];
const HIM_STREET_REJECT_TOASTS: &[&str] = &[
    "\"Keep walking, lady. Not interested.\"",
    "He scoffs, shakes his head, and brushes right past you.",
    "\"Seriously? Try that on someone else.\"",
    "Curved! He waves you off and keeps moving down the block.",
];
const HIM_BOLD_NOT_YET_TOASTS: &[&str] = &[
    "\"Damn. Slow down, I don't even know your name.\"",
    "\"Straight to that? Buy me a drink first.\"",
];
const HIM_NOT_YET_TOASTS: &[&str] = &[
    "\"Okay, I'm listening. Not sold yet.\"",
    "\"Hm. That's it? What else you got?\"",
    "\"That line? Really? Alright, talk to me.\"",
];
const HIM_CHAT_RIGHT_TOASTS: &[&str] = &["He grins. That landed.", "He laughs. Keep going.", "He steps a little closer."];
const HIM_CHAT_WRONG_TOASTS: &[&str] = &["He looks away. Wrong move.", "\"Uh... okay.\" That didn't land.", "He checks his phone. You're losing him."];

/// One thing the target says in the chat after a rejection. The words hint at which reply fits.
#[derive(Clone, Copy)]
struct ChatLine {
    says: &'static CStr,
    right: &'static CStr,
    wrong: &'static CStr,
}

const CHAT_LINES: &[ChatLine] = &[
    ChatLine {
        says: c"\"Let me guess, you say that to every girl out here.\"",
        right: c"\"Only the ones who'd call me out on it.\"",
        wrong: c"\"Yeah, and it usually works.\"",
    },
    ChatLine {
        says: c"\"I've had a really long day. I'm not in the mood for games.\"",
        right: c"\"Fair. Want to tell me about it?\"",
        wrong: c"\"Come on, smile a little.\"",
    },
    ChatLine {
        says: c"\"So what do you even do?\" She sounds actually curious.",
        right: c"\"Odd jobs. Nothing I'd brag about.\"",
        wrong: c"\"I'm kind of a big deal around here.\"",
    },
    ChatLine {
        says: c"\"Okay, make me laugh. You've got one shot.\"",
        right: c"\"I practiced this in the mirror. It went better there.\"",
        wrong: c"\"I'm not really the funny type.\"",
    },
    ChatLine {
        says: c"She looks you up and down. \"You always dress like that?\"",
        right: c"\"This is me making an effort.\"",
        wrong: c"\"You're one to talk.\"",
    },
    ChatLine {
        says: c"\"My friends are waiting for me, you know.\"",
        right: c"\"Then I'll be quick. One minute, and you decide.\"",
        wrong: c"\"Forget them, they can wait.\"",
    },
    ChatLine {
        says: c"\"My ex had that same confidence. Didn't end well.\"",
        right: c"\"Then let's go slow. No pressure.\"",
        wrong: c"\"Sounds like he couldn't handle you.\"",
    },
    ChatLine {
        says: c"\"I just moved here. I barely know the city.\"",
        right: c"\"What made you pick Vice City?\"",
        wrong: c"\"It's easy. Just stick with me.\"",
    },
    ChatLine {
        says: c"She tries not to smile. \"You don't give up, do you?\"",
        right: c"\"Say the word and I'm gone. But you're smiling.\"",
        wrong: c"\"Never. I always get what I want.\"",
    },
    ChatLine {
        says: c"\"I like people who do crazy stuff. You look kind of safe.\"",
        right: c"\"Give me a day and I'll ruin that opinion.\"",
        wrong: c"\"Safe is good. I'm in bed by ten.\"",
    },
    ChatLine {
        says: c"\"I hate when guys only talk about themselves.\"",
        right: c"\"Then your turn. What are you into?\"",
        wrong: c"\"Same. Like this one time, I...\"",
    },
    ChatLine {
        says: c"\"You seem nervous.\" She says it kindly.",
        right: c"\"A little. You're kind of intimidating.\"",
        wrong: c"\"Me? Nervous? Please.\"",
    },
];

/// What he says in Lucia's chat after turning her down.
const HIM_CHAT_LINES: &[ChatLine] = &[
    ChatLine {
        says: c"\"Women like you don't just walk up to guys like me. What's the catch?\"",
        right: c"\"No catch. I liked what I saw.\"",
        wrong: c"\"Maybe I need a driver. Kidding. Mostly.\"",
    },
    ChatLine {
        says: c"\"Long shift. I'm dead on my feet.\"",
        right: c"\"Then sit with me a minute. Tell me about it.\"",
        wrong: c"\"Wake up, papi. I'm right here.\"",
    },
    ChatLine {
        says: c"\"So what do you do?\" He sounds actually curious.",
        right: c"\"A little of this, a little of that. Nothing I'd put on a resume.\"",
        wrong: c"\"Way more than you could handle.\"",
    },
    ChatLine {
        says: c"\"Go on then. Impress me.\"",
        right: c"\"I don't do impressions. I do the real thing.\"",
        wrong: c"\"I shouldn't have to. Look at me.\"",
    },
    ChatLine {
        says: c"He looks you up and down. \"You always this direct?\"",
        right: c"\"Only when it's worth it.\"",
        wrong: c"\"Only with guys who look desperate.\"",
    },
    ChatLine {
        says: c"\"My boys are waiting on me, you know.\"",
        right: c"\"Then I'll be quick. One drink, and you decide.\"",
        wrong: c"\"Ditch them. They'll live.\"",
    },
    ChatLine {
        says: c"\"Last girl who talked to me like this stole my car.\"",
        right: c"\"Keep your keys. I've got my own ride.\"",
        wrong: c"\"Sounds like you deserved it.\"",
    },
    ChatLine {
        says: c"\"I'm not from around here. This city's a lot.\"",
        right: c"\"Where are you from? What brought you down here?\"",
        wrong: c"\"Stick with me and you'll be fine.\"",
    },
    ChatLine {
        says: c"He can't hide the grin. \"You're not gonna let this go, huh?\"",
        right: c"\"Tell me to walk and I'm gone. But you're smiling.\"",
        wrong: c"\"Nope. I always get what I want.\"",
    },
    ChatLine {
        says: c"\"I like a girl with a little danger in her. You seem sweet.\"",
        right: c"\"Sweet? Give me one night to fix that.\"",
        wrong: c"\"Sweet's good. I'm in bed by ten.\"",
    },
    ChatLine {
        says: c"\"Most girls in here just want someone to pay their tab.\"",
        right: c"\"First round's on me, then.\"",
        wrong: c"\"Smart girls. What are you drinking?\"",
    },
    ChatLine {
        says: c"\"You seem nervous.\" He says it kindly.",
        right: c"\"A little. You're kind of intimidating.\"",
        wrong: c"\"Me? Nervous? Please.\"",
    },
];

/// Every line used while flirting with one gender.
struct FlirtLines {
    club_accept: &'static [&'static str],
    street_accept: &'static [&'static str],
    club_reject: &'static [&'static str],
    street_reject: &'static [&'static str],
    bold_not_yet: &'static [&'static str],
    not_yet: &'static [&'static str],
    chat_right: &'static [&'static str],
    chat_wrong: &'static [&'static str],
    chat: &'static [ChatLine],
}

const LINES_FOR_WOMEN: FlirtLines = FlirtLines {
    club_accept: CLUB_ACCEPT_TOASTS,
    street_accept: STREET_ACCEPT_TOASTS,
    club_reject: CLUB_REJECT_TOASTS,
    street_reject: STREET_REJECT_TOASTS,
    bold_not_yet: BOLD_NOT_YET_TOASTS,
    not_yet: NOT_YET_TOASTS,
    chat_right: CHAT_RIGHT_TOASTS,
    chat_wrong: CHAT_WRONG_TOASTS,
    chat: CHAT_LINES,
};

const LINES_FOR_MEN: FlirtLines = FlirtLines {
    club_accept: HIM_CLUB_ACCEPT_TOASTS,
    street_accept: HIM_STREET_ACCEPT_TOASTS,
    club_reject: HIM_CLUB_REJECT_TOASTS,
    street_reject: HIM_STREET_REJECT_TOASTS,
    bold_not_yet: HIM_BOLD_NOT_YET_TOASTS,
    not_yet: HIM_NOT_YET_TOASTS,
    chat_right: HIM_CHAT_RIGHT_TOASTS,
    chat_wrong: HIM_CHAT_WRONG_TOASTS,
    chat: HIM_CHAT_LINES,
};

// Two women, or two men: the same lines without those that are meant for the other gender.
const LINES_AMONG_WOMEN: FlirtLines = FlirtLines {
    club_reject: &[CLUB_REJECT_TOASTS[0], CLUB_REJECT_TOASTS[1], CLUB_REJECT_TOASTS[3]],
    chat: &[
        CHAT_LINES[0], CHAT_LINES[1], CHAT_LINES[2], CHAT_LINES[3], CHAT_LINES[4], CHAT_LINES[5],
        CHAT_LINES[6], CHAT_LINES[7], CHAT_LINES[8], CHAT_LINES[9], CHAT_LINES[11],
    ],
    ..LINES_FOR_WOMEN
};
const LINES_AMONG_MEN: FlirtLines = FlirtLines {
    club_reject: &[HIM_CLUB_REJECT_TOASTS[1], HIM_CLUB_REJECT_TOASTS[3]],
    street_reject: &[HIM_STREET_REJECT_TOASTS[1], HIM_STREET_REJECT_TOASTS[2], HIM_STREET_REJECT_TOASTS[3]],
    chat: &[
        HIM_CHAT_LINES[2], HIM_CHAT_LINES[3], HIM_CHAT_LINES[4], HIM_CHAT_LINES[5], HIM_CHAT_LINES[7],
        HIM_CHAT_LINES[8], HIM_CHAT_LINES[11],
    ],
    ..LINES_FOR_MEN
};

/// `Chat::used` holds one bit per line.
const _: () = assert!(CHAT_LINES.len() <= u32::BITS as usize && HIM_CHAT_LINES.len() <= u32::BITS as usize);

impl ActiveProtagonist {
    fn opener_clips(self, approach: FlirtApproach) -> &'static [(&'static str, &'static str)] {
        match (self, approach) {
            (Self::Jason, FlirtApproach::Bold) => JASON_BOLD_CLIPS,
            (Self::Jason, _) => JASON_SMOOTH_CLIPS,
            (Self::Lucia, FlirtApproach::Bold) => LUCIA_BOLD_CLIPS,
            (Self::Lucia, _) => LUCIA_SMOOTH_CLIPS,
        }
    }
}

/// Who talks, and whether to a man.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pair {
    flirter: ActiveProtagonist,
    him: bool,
}

impl Pair {
    fn lines(self) -> &'static FlirtLines {
        match (self.flirter, self.him) {
            (ActiveProtagonist::Jason, false) => &LINES_FOR_WOMEN,
            (ActiveProtagonist::Jason, true) => &LINES_AMONG_MEN,
            (ActiveProtagonist::Lucia, true) => &LINES_FOR_MEN,
            (ActiveProtagonist::Lucia, false) => &LINES_AMONG_WOMEN,
        }
    }

    fn accept_clips(self) -> &'static [(&'static str, &'static str)] {
        if self.him { MALE_ACCEPT_CLIPS } else { FEMALE_ACCEPT_CLIPS }
    }

    fn reject_clips(self) -> &'static [(&'static str, &'static str)] {
        if self.him { MALE_REJECT_CLIPS } else { FEMALE_REJECT_CLIPS }
    }
}

/// A kind gesture of somebody who likes what the player does.
pub(crate) struct Gesture(Option<PendingAnim>);

impl Gesture {
    pub(crate) fn kind(ped: usize, handle: u32, now_ms: u64) -> Self {
        let clips = if is_ped_male_human(ped) { MALE_ACCEPT_CLIPS } else { FEMALE_ACCEPT_CLIPS };
        let short: Vec<_> = clips.iter().filter(|c| c.0 != DICT_FEMALE_FLIRT_IDLE).collect();
        let &(dict, clip) = short[roll_0_99(now_ms, handle, 0x6B) as usize % short.len()];
        Self(Some(PendingAnim { attempts: 60, ..PendingAnim::new(ped, dict, clip) }))
    }

    /// Script thread under `RVA_NATIVES_LOCK`.
    pub(crate) unsafe fn pump(&mut self) {
        unsafe { pump_anim_req_locked(&mut self.0) };
    }

    pub(crate) fn began(&self) -> bool {
        self.0.is_some_and(|a| a.dispatched)
    }
}

/// Somebody the player has turned down: they swear, wave it off, and then go.
pub(crate) struct Scorn {
    ped: usize,
    handle: u32,
    ends_ms: u64,
    anim: Option<PendingAnim>,
    /// Came on foot by himself: he is sent on his way here.
    walk_up: bool,
}

/// So long somebody turned down stays to say what they think of it.
const SCORN_MS: u64 = 2_600;

impl Scorn {
    /// None if they sit in a car: then only the words are heard.
    pub(crate) fn new(ped: usize, walk_up: bool, now_ms: u64) -> Option<Self> {
        if !is_ped_live(ped) || is_ped_dead_or_dying(ped) {
            return None;
        }
        let handle = entity_handle(ped)?;
        crate::audio::request_ambient_speech(ped, &[CTX_GENERIC_CURSE_HIGH, CTX_GET_LOST, CTX_GENERIC_SHOCKED]);
        if ped_current_vehicle(ped).is_some() {
            return None;
        }
        let clips = if is_ped_male_human(ped) { MALE_REJECT_CLIPS } else { FEMALE_REJECT_CLIPS };
        let (dict, clip) = clips[roll_0_99(now_ms, handle, 0x5C) as usize % clips.len()];
        // (Asked for at every frame, so it takes more tries than in a talk.)
        let anim = PendingAnim { attempts: 60, ..PendingAnim::new(ped, dict, clip) };
        Some(Self { ped, handle, ends_ms: now_ms + SCORN_MS, anim: Some(anim), walk_up })
    }

    /// True once they have had their say. Script thread under `RVA_NATIVES_LOCK`.
    pub(crate) unsafe fn pump(&mut self, now_ms: u64) -> bool {
        let same = is_ped_live(self.ped) && entity_handle(self.ped) == Some(self.handle) && !is_ped_dead_or_dying(self.ped);
        // SAFETY: on the script thread, as said.
        unsafe {
            // (Whoever came by himself may belong to a mission by now, or be in a fight.)
            if !same || (self.walk_up && !crate::ambient::eligible_locked(ActiveProtagonist::Lucia, self.ped, self.handle)) {
                return true;
            }
            if now_ms < self.ends_ms {
                pump_anim_req_locked(&mut self.anim);
                return false;
            }
            if self.walk_up && !aggressive(self.ped) {
                task_wander_standard_locked(self.ped, DEFAULT_NAVMESH_FINAL_HEADING, 0);
            }
        }
        true
    }
}

/// Whom the player may talk to: with "Talk to Everyone" also those of the same gender.
fn may_talk_to(flirter: ActiveProtagonist, ped: usize) -> bool {
    is_flirt_target(flirter, ped)
        || (with_everyone()
            && (is_ped_female_human(ped) || is_ped_male_human(ped))
            && !is_jason_ped(ped) && !is_lucia_ped(ped) && !is_mandy_ped(ped) && !is_in_uniform(ped))
}

pub(super) fn is_flirt_target(flirter: ActiveProtagonist, ped: usize) -> bool {
    if is_in_uniform(ped) {
        return false;
    }
    match flirter {
        ActiveProtagonist::Jason => is_ped_female_human(ped) && !is_lucia_ped(ped) && !is_mandy_ped(ped),
        ActiveProtagonist::Lucia => is_ped_male_human(ped) && !is_jason_ped(ped),
    }
}

/// Interest needed for a yes; at 0 it's a final no.
const CHAT_INTEREST_GOAL: u8 = 4;

const FLIRT_MAX_DIST_M: f32 = 3.2;
const FLIRT_MAX_DZ_M: f32 = 1.8;
const FLIRT_ABORT_DIST_M: f32 = 6.5;
const REJECT_COOLDOWN_MS: u64 = 180_000; // 3 minutes per rejected ped handle
const REACTION_ACCEPT_DURATION_MS: u64 = 1_800;
const REACTION_REJECT_DURATION_MS: u64 = 2_400;
const FACE_HOLD_TASK_MS: i32 = 8_000;
const AMBIENT_APPROACH_ABORT_DIST_M: f32 = 25.0;
const AMBIENT_APPROACH_TIMEOUT_MS: u64 = 12_000;
const AMBIENT_ACCEPT_BONUS_PCT: u32 = 15;

// ============================================================================
// Settings & Difficulty Presets (Pause Menu)
// ============================================================================

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlirtDifficulty {
    /// ~40% average rejection in clubs, ~50% average rejection on streets.
    Normal = 0,
    /// ~20% average rejection in clubs, ~25% average rejection on streets.
    Easy = 1,
    /// ~60% average rejection in clubs, ~70% average rejection on streets.
    Hard = 2,
    /// 0% rejection everywhere (always accepts).
    AlwaysYes = 3,
}

impl FlirtDifficulty {
    pub fn from_idx(idx: usize) -> Self {
        match idx {
            1 => Self::Easy,
            2 => Self::Hard,
            3 => Self::AlwaysYes,
            _ => Self::Normal,
        }
    }

    pub const fn labels() -> &'static [&'static str] {
        &[
            "Normal (40% Club / 50% Street Reject)",
            "Easy (20% Club / 25% Street Reject)",
            "Hard (60% Club / 70% Street Reject)",
            "Always Yes (0% Rejection)",
        ]
    }
}

static FLIRT_ENABLED: AtomicBool = AtomicBool::new(true);
static WITH_EVERYONE: AtomicBool = AtomicBool::new(true);
static FLIRT_DIFFICULTY: AtomicU8 = AtomicU8::new(FlirtDifficulty::Normal as u8);
static FLIRT_DIFFICULTY_LUCIA: AtomicU8 = AtomicU8::new(FlirtDifficulty::Normal as u8);
static HAS_SCRIPT_WORK: AtomicBool = AtomicBool::new(false);
static IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static LAST_PUMP_MS: AtomicU64 = AtomicU64::new(0);

pub fn is_enabled() -> bool {
    FLIRT_ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    FLIRT_ENABLED.store(on, Ordering::Relaxed);
    if !on {
        request_abort("flirt toggle disabled");
    }
}

pub fn with_everyone() -> bool {
    WITH_EVERYONE.load(Ordering::Relaxed)
}

pub fn set_with_everyone(on: bool) {
    WITH_EVERYONE.store(on, Ordering::Relaxed);
}

pub fn difficulty_idx() -> usize {
    FLIRT_DIFFICULTY.load(Ordering::Relaxed) as usize
}

pub fn set_difficulty_idx(idx: usize) {
    FLIRT_DIFFICULTY.store(FlirtDifficulty::from_idx(idx) as u8, Ordering::Relaxed);
}

pub fn lucia_difficulty_idx() -> usize {
    FLIRT_DIFFICULTY_LUCIA.load(Ordering::Relaxed) as usize
}

pub fn set_lucia_difficulty_idx(idx: usize) {
    FLIRT_DIFFICULTY_LUCIA.store(FlirtDifficulty::from_idx(idx) as u8, Ordering::Relaxed);
}

/// Rejection-chance preset of whoever is flirting.
fn difficulty_for(flirter: ActiveProtagonist) -> FlirtDifficulty {
    FlirtDifficulty::from_idx(match flirter {
        ActiveProtagonist::Jason => difficulty_idx(),
        ActiveProtagonist::Lucia => lucia_difficulty_idx(),
    })
}

#[inline]
pub fn has_script_work() -> bool {
    HAS_SCRIPT_WORK.load(Ordering::Acquire)
}

/// Pure helper returning the club/bar venue name if `arch_key` is a verified club/bar MLO.
pub fn club_name_for_arch_key(arch_key: u64) -> Option<&'static str> {
    if arch_key == 0 {
        return None;
    }
    CLUB_INTERIORS
        .iter()
        .find_map(|&(k, name)| (k == arch_key).then_some(name))
}

/// Live club context check: returns `Some(venue_name)` inside any verified club/bar interior
/// (or inside Shore Club proximity), or `None` on Vice City streets.
pub fn detect_club_context(pos: Vec3) -> Option<&'static str> {
    let h = get_interior_at_coords(pos);
    if h > 0 {
        if let Some((arch_key, _, _)) = interior_proxy_info(h) {
            if let Some(name) = club_name_for_arch_key(arch_key) {
                return Some(name);
            }
        }
    }
    if pos.dist_2d(SHORE_CLUB_CENTER) <= SHORE_CLUB_RADIUS_M && (pos.z - SHORE_CLUB_CENTER.z).abs() <= 10.0 {
        return Some("Shore Club");
    }
    None
}

/// Pure helper returning acceptance probability in `0..=100` for `(difficulty, is_club, approach)`.
pub fn acceptance_chance_pct(diff: FlirtDifficulty, is_club: bool, approach: FlirtApproach) -> u32 {
    if approach == FlirtApproach::WalkAway {
        return 0;
    }
    match (diff, is_club, approach) {
        (FlirtDifficulty::AlwaysYes, _, _) => 100,
        (FlirtDifficulty::Normal, true, FlirtApproach::Smooth) => 68,
        (FlirtDifficulty::Normal, true, FlirtApproach::Bold) => 52,
        (FlirtDifficulty::Normal, false, FlirtApproach::Smooth) => 56,
        (FlirtDifficulty::Normal, false, FlirtApproach::Bold) => 42,
        (FlirtDifficulty::Easy, true, FlirtApproach::Smooth) => 86,
        (FlirtDifficulty::Easy, true, FlirtApproach::Bold) => 74,
        (FlirtDifficulty::Easy, false, FlirtApproach::Smooth) => 80,
        (FlirtDifficulty::Easy, false, FlirtApproach::Bold) => 66,
        (FlirtDifficulty::Hard, true, FlirtApproach::Smooth) => 46,
        (FlirtDifficulty::Hard, true, FlirtApproach::Bold) => 32,
        (FlirtDifficulty::Hard, false, FlirtApproach::Smooth) => 36,
        (FlirtDifficulty::Hard, false, FlirtApproach::Bold) => 22,
        (_, _, FlirtApproach::WalkAway) => 0,
    }
}

fn effective_acceptance_chance_pct(
    diff: FlirtDifficulty,
    is_club: bool,
    approach: FlirtApproach,
    initiated_by_her: bool,
) -> u32 {
    let base = acceptance_chance_pct(diff, is_club, approach);
    if is_club && initiated_by_her && approach != FlirtApproach::WalkAway {
        (base + AMBIENT_ACCEPT_BONUS_PCT).min(100)
    } else {
        base
    }
}

/// Pure deterministic mixer producing `0..100` from live session entropy (`now_ms`, `handle`, `salt`).
#[inline]
pub(super) fn roll_0_99(now_ms: u64, handle: u32, salt: u64) -> u32 {
    let mut x = now_ms
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((handle as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(salt.wrapping_mul(0x94D0_49BB_1331_11EB));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x % 100) as u32
}

fn in_flirt_range(player: Vec3, target: Vec3) -> bool {
    (target.z - player.z).abs() <= FLIRT_MAX_DZ_M
        && (0.3..=FLIRT_MAX_DIST_M).contains(&player.dist_2d(target))
}

fn peds_in_flirt_range(player: usize, target: usize) -> bool {
    entity_world_pos(player).zip(entity_world_pos(target)).is_some_and(|(from, to)| in_flirt_range(from, to))
}

fn eligible_target(target: &focus::Target, cooldowns: &mut CooldownList, now: u64) -> bool {
    let focus::Target { player, ped, handle } = *target;
    let Some(flirter) = active_protagonist() else { return false };
    peds_in_flirt_range(player, ped)
        && !is_ped_dead_or_dying(ped) && ped_current_vehicle(ped).is_none()
        && may_talk_to(flirter, ped)
        && !beyond_talk(player, ped)
        && !cooldowns.is_cooled_down(handle, now) && !crate::bootycall::is_dismissing_ped(ped, handle)
}

/// The start key: talk to whoever the player looks at, and let OStimGTA begin after a yes.
/// False while flirting is switched off.
pub(crate) fn request_talk() -> bool {
    if !crate::is_enabled() || !is_enabled() {
        return false;
    }
    if let Ok(mut st) = STATE.lock() {
        st.talk_ms = crate::now_ms().max(1);
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
    }
    true
}

/// So long the start key counts.
const TALK_MS: u64 = 1_500;

/// How far from the middle of the picture somebody is, if they are clearly in it.
fn off_the_middle(x: f32) -> Option<f32> {
    Some(x.abs()).filter(|x| *x <= 0.75)
}

/// Whom the player looks at, close enough to talk. Script thread under `RVA_NATIVES_LOCK`.
fn looked_at(cooldowns: &mut CooldownList, now: u64) -> Option<focus::Target> {
    let player = local_player_ped().filter(|&p| is_ped_live(p))?;
    let from = entity_world_pos(player)?;
    let camera = crate::camera::live_camera()?;
    let mut all = Vec::new();
    for_each_live_ped(player, |ped, pos, _| {
        if in_flirt_range(from, pos)
            && let Some((x, ..)) = camera.project_world_ndc(pos, toji_ui::picture_aspect())
            && let Some(off) = off_the_middle(x)
        {
            all.push((off, ped));
        }
    });
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().find_map(|(_, ped)| {
        let target = focus::Target { player, ped, handle: entity_handle(ped)? };
        eligible_target(&target, cooldowns, now).then_some(target)
    })
}

/// Nobody further than this counts as a fight around the two.
const TROUBLE_DIST_M: f32 = 12.0;

/// Fighting somebody, or running from something. Script thread under `RVA_NATIVES_LOCK`.
fn aggressive(ped: usize) -> bool {
    // SAFETY: on the script thread, as said.
    unsafe {
        entity_to_ref16_locked(ped).is_some_and(|r| {
            natives::in_combat_with(r.0, [0, 0]) || natives::in_melee(r.0) || natives::fleeing(r.0)
        })
    }
}

/// Whether nobody could start a talk with them now: they run away, or the player fights as well.
/// (Who is only angry calms down as the talk begins.) Script thread under `RVA_NATIVES_LOCK`.
fn beyond_talk(player: usize, ped: usize) -> bool {
    // SAFETY: on the script thread, as said.
    unsafe {
        let (Some(me), Some(them)) = (entity_to_ref16_locked(player), entity_to_ref16_locked(ped)) else { return true };
        natives::fleeing(them.0) || (aggressive(ped) && (natives::armed(me.0) || natives::in_melee(me.0)))
    }
}

/// So often a target who turns on the player is calmed in one talk. (Then something else is wrong.)
const PEACE_TRIES: u8 = 8;

/// While the talk lasts, the target does not attack: whoever starts to is stopped at once.
/// True if they had to be. Script thread under `RVA_NATIVES_LOCK`.
fn keep_peace(st: &mut FlirtState, player: usize) -> bool {
    let ped = st.target_ped;
    if !st.held || st.calmed.is_none_or(|c| c.stopped >= PEACE_TRIES) {
        return false;
    }
    // SAFETY: on the script thread, as said.
    unsafe {
        let (Some(me), Some(them)) = (entity_to_ref16_locked(player), entity_to_ref16_locked(ped)) else { return false };
        let attacks = natives::in_combat_with(them.0, me.0) || natives::in_combat_with(them.0, [0, 0]) || natives::in_melee(them.0);
        if !attacks || natives::fleeing(them.0) {
            return false;
        }
        // (This also takes away what they were angry about.)
        let _ = set_ped_blocking_non_temp_events_locked(ped, true);
        clear_ped_tasks_immediately_real_locked(ped, true);
    }
    // (They are turned to the player anew.)
    (st.stance, st.turns) = (Stance::Loose, 0);
    if let Some(c) = &mut st.calmed {
        c.stopped += 1;
        tracing::info!("intimacy/flirt: the target got angry in the talk and is calmed, time {}", c.stopped);
    }
    true
}

/// Why the talk must end at once. Script thread under `RVA_NATIVES_LOCK`.
fn trouble(player: usize, target: usize) -> Option<&'static str> {
    // SAFETY: on the script thread, as said.
    unsafe {
        let (me, them) = (entity_to_ref16_locked(player)?.0, entity_to_ref16_locked(target)?.0);
        if natives::fleeing(them) {
            return Some("the target flees");
        }
        if natives::in_combat_with(them, me) || aggressive(target) {
            return Some("the target fights");
        }
        let here = entity_world_pos(player)?;
        let mut near = Vec::new();
        for_each_live_ped(player, |ped, pos, _| {
            if ped != target && pos.dist(here) <= TROUBLE_DIST_M {
                near.push(ped);
            }
        });
        near.into_iter()
            .filter_map(|ped| entity_to_ref16_locked(ped))
            .any(|r| natives::in_combat_with(r.0, me) || natives::in_combat_with(r.0, them))
            .then_some("a fight close by")
    }
}

/// During the questions the target says nothing of their own ("back off" and the like).
/// Script thread under `RVA_NATIVES_LOCK`.
fn hush(st: &mut FlirtState, silent: bool) {
    if st.hushed == silent {
        return;
    }
    let same = is_ped_live(st.target_ped) && entity_handle(st.target_ped) == Some(st.target_handle);
    // SAFETY: on the script thread, as said.
    unsafe {
        if same && let Some(who) = entity_to_ref16_locked(st.target_ped) {
            // (What they are saying now, perhaps an answer to the player, they say to the end.)
            if silent && natives::speaks(who.0) {
                return;
            }
            natives::hush(who.0, silent);
        }
    }
    st.hushed = silent;
}

/// Whether the target is still getting up. Script thread under `RVA_NATIVES_LOCK`.
fn still_rising(st: &mut FlirtState, now_ms: u64) -> bool {
    let Some(since) = st.rising else { return false };
    let took = now_ms.saturating_sub(since);
    // SAFETY: on the script thread, as said.
    let how = unsafe { crate::seat::rising(st.target_ped, took) };
    if how == crate::seat::Rise::Wait {
        return true;
    }
    if how == crate::seat::Rise::Stuck {
        // SAFETY: as above.
        unsafe { clear_ped_tasks_immediately_real_locked(st.target_ped, true) };
    }
    tracing::info!("intimacy/flirt: the target got up after {took} ms ({how:?})");
    st.rising = None;
    (st.stance, st.turns) = (Stance::Loose, 0);
    st.stood_at = entity_world_pos(st.target_ped);
    false
}

/// Nobody around the player complains about somebody who only comes close, bare-handed and in peace.
/// Every frame. Script thread under `RVA_NATIVES_LOCK`.
pub(crate) unsafe fn soothe(now_ms: u64) {
    static LOOKED_MS: AtomicU64 = AtomicU64::new(0);
    static NEAR: AtomicBool = AtomicBool::new(false);
    if now_ms.saturating_sub(LOOKED_MS.load(Ordering::Relaxed)) >= 300 {
        LOOKED_MS.store(now_ms, Ordering::Relaxed);
        NEAR.store(crate::is_enabled() && is_enabled() && somebody_to_soothe(), Ordering::Relaxed);
    }
    if NEAR.load(Ordering::Relaxed) {
        // SAFETY: on the script thread, as said.
        unsafe { natives::keep_calm() };
    }
}

fn somebody_to_soothe() -> bool {
    let Some(player) = local_player_ped().filter(|&p| is_ped_live(p)) else { return false };
    let (Some(flirter), Some(here)) = (active_protagonist(), entity_world_pos(player)) else { return false };
    if !crate::ambient::in_free_roam() || ped_current_vehicle(player).is_some() {
        return false;
    }
    // SAFETY: only called on the script thread.
    let peaceful = unsafe { entity_to_ref16_locked(player).is_some_and(|me| stays_calm(natives::armed(me.0), natives::in_melee(me.0))) };
    if !peaceful {
        return false;
    }
    let mut near = Vec::new();
    for_each_live_ped(player, |ped, pos, _| {
        if pos.dist(here) <= SOOTHE_M {
            near.push(ped);
        }
    });
    near.into_iter().any(|ped| may_talk_to(flirter, ped) && !is_ped_dead_or_dying(ped) && !aggressive(ped))
}

const SOOTHE_M: f32 = 4.0;

/// Keeps the target from walking off, or lets them go again. Script thread under `RVA_NATIVES_LOCK`.
fn hold_target(st: &mut FlirtState, hold: bool) {
    if st.held == hold {
        return;
    }
    st.held = hold;
    let ped = st.target_ped;
    if hold {
        crate::emotes::let_go(ped);
        make_peace(st);
    } else {
        let_react(st);
    }
    let same = is_ped_live(ped) && entity_handle(ped) == Some(st.target_handle);
    st.stood_at = if hold { entity_world_pos(ped) } else { None };
    st.stopped = 0;
    st.turns = 0;
    st.stance = Stance::Loose;
    (st.stepping_ms, st.steps) = (0, 0);
    if !hold {
        st.rising = None;
        hush(st, false);
    }
    if std::mem::take(&mut st.fastened) && same {
        // SAFETY: on the script thread, as said.
        unsafe { freeze_entity_locked(ped, false) };
    }
    // (Once they come along, the companion's own code decides about this.)
    if same && (hold || crate::bootycall::active_companion_ped() != Some(ped)) {
        // SAFETY: on the script thread, as said.
        unsafe { set_ped_blocking_non_temp_events_locked(ped, hold) };
    }
}

const DRIFT_M: f32 = 0.45;
/// Whoever still walks after so many stops is fastened to the place. (Not before: their legs may go on.)
const STOPS: u8 = 3;

/// While the dialog is open: whoever walks on all the same is stopped again.
/// Script thread under `RVA_NATIVES_LOCK`.
fn keep_in_place(st: &mut FlirtState, player: usize, now_ms: u64) {
    if st.fastened || !st.held {
        return;
    }
    let ped = st.target_ped;
    let moved = st.stood_at.zip(entity_world_pos(ped)).map_or(0.0, |(a, b)| a.dist_2d(b));
    if moved <= DRIFT_M {
        return;
    }
    st.stopped += 1;
    tracing::info!("intimacy/flirt: the target walked on ({moved:.1} m) and is stopped, time {}", st.stopped);
    st.stood_at = entity_world_pos(ped);
    // SAFETY: on the script thread, as said; `hold_target` lets them go again.
    unsafe {
        clear_ped_tasks_immediately_real_locked(ped, true);
        if st.stopped < STOPS {
            face_player_locked(st, player, now_ms);
        } else {
            freeze_entity_locked(ped, true);
            st.fastened = true;
        }
    }
}

/// What the target was last told to do while the player talks to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stance {
    Loose,
    Turning,
    Standing,
}

const TURN_SCRIPT_TASK: u32 = 0x05;
const WALK_SCRIPT_TASK: u32 = 0x41;
/// Whoever will not turn around after so many orders just stands there.
const TURNS: u8 = 4;
/// Short, so that nobody is left standing there long after the talk.
const STAND_TASK_MS: i32 = 6_000;
const STAND_REFRESH_MS: u64 = 4_500;
/// Turning around takes a few steps; that is not walking off.
const TURN_DRIFT_M: f32 = 1.5;

/// How far `to` lies from where someone at `from` looks, in degrees (0 to 180).
fn degrees_off(yaw: f32, from: Vec3, to: Vec3) -> f32 {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let ahead = -yaw.sin() * dx + yaw.cos() * dy;
    let aside = yaw.cos() * dx + yaw.sin() * dy;
    aside.atan2(ahead).abs().to_degrees()
}

/// The next thing to tell the target, if any: turn to the player first, then stand and idle.
/// `turns`: how often they were told to turn already, without success.
fn next_stance(stance: Stance, off: f32, turning: bool, since_ms: u64, turns: u8) -> Option<Stance> {
    let given_up = turns >= TURNS;
    match stance {
        Stance::Loose => Some(if off <= 25.0 || given_up { Stance::Standing } else { Stance::Turning }),
        Stance::Turning if off <= 15.0 || (!turning && off <= 45.0 && since_ms >= 500) => Some(Stance::Standing),
        Stance::Turning if !turning && since_ms >= 400 => Some(if given_up { Stance::Standing } else { Stance::Turning }),
        Stance::Turning if since_ms >= 3_500 => Some(Stance::Standing),
        Stance::Standing if off > 55.0 && !given_up => Some(Stance::Turning),
        Stance::Standing if since_ms >= STAND_REFRESH_MS => Some(Stance::Standing),
        _ => None,
    }
}

/// A step or two towards the player: whoever takes them has turned around. The place and the heading there.
fn step_to_player(here: Vec3, player: Vec3) -> Option<(Vec3, f32)> {
    let dist = here.dist_2d(player);
    if !dist.is_finite() || dist < 0.4 {
        return None;
    }
    let dir = Vec3::new((player.x - here.x) / dist, (player.y - here.y) / dist, 0.0);
    let step = (dist - 1.3).clamp(0.3, 1.0);
    Some((here.add(dir.scale(step)), (-dir.x).atan2(dir.y)))
}

/// Closer than this the target makes room.
const CLOSE_M: f32 = 0.95;
/// So far from the player they stand then.
const ROOM_M: f32 = 1.35;
/// From here on a step to the player leaves room enough.
const TOWARDS_M: f32 = 1.6;
const STEP_MS: u64 = 2_500;
const STEPS: u8 = 2;

/// Places a step away with room between the two, the most natural first (little turning, a short way),
/// each with the heading that looks at the player.
fn places_with_room(here: Vec3, yaw: f32, player: Vec3) -> Vec<(Vec3, f32)> {
    let dist = here.dist_2d(player);
    if !dist.is_finite() {
        return Vec::new();
    }
    // (One inside the other: straight ahead.)
    let away = if dist < 0.05 { [-yaw.sin(), yaw.cos()] } else { [(here.x - player.x) / dist, (here.y - player.y) / dist] };
    let mut all: Vec<(f32, Vec3, f32)> = [0.0_f32, 35.0, -35.0, 70.0, -70.0]
        .into_iter()
        .filter_map(|by| {
            let (sin, cos) = by.to_radians().sin_cos();
            let dir = [away[0] * cos - away[1] * sin, away[0] * sin + away[1] * cos];
            let to = Vec3::new(player.x + dir[0] * ROOM_M, player.y + dir[1] * ROOM_M, here.z);
            let way = here.dist_2d(to);
            // (A shorter one would be over before it began, a longer one is a walk.)
            (0.35..=1.45).contains(&way).then(|| (degrees_off(yaw, here, to) / 90.0 + way, to, dir[0].atan2(-dir[1])))
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, to, yaw)| (to, yaw)).collect()
}

/// The first of those places with floor to stand on.
fn free_place(here: Vec3, yaw: f32, player: Vec3) -> Option<(Vec3, f32)> {
    places_with_room(here, yaw, player)
        .into_iter()
        .find_map(|(to, yaw)| crate::rva::probe_clear_floor(to.x, to.y, here.z).map(|floor| (floor, yaw)))
}

/// Whoever is talked to does not stand there as if a fight was about to begin.
/// Script thread under `RVA_NATIVES_LOCK`.
fn drop_guard(ped: usize, handle: u32) {
    static SEEN: AtomicU64 = AtomicU64::new(0);
    // SAFETY: on the script thread, as said.
    unsafe {
        let Some(who) = entity_to_ref16_locked(ped) else { return };
        let (guard, strafes) = (natives::on_guard(who.0), natives::strafing(who.0));
        if guard {
            natives::at_ease(who.0);
        }
        let now = u64::from(handle) << 2 | u64::from(strafes) << 1 | u64::from(guard);
        if SEEN.swap(now, Ordering::Relaxed) != now {
            tracing::info!("intimacy/flirt: ped={ped:#x} on guard={guard}, steps sideways={strafes}");
        }
    }
}

/// While the dialog is open: the target turns to the player and stays there.
/// Script thread under `RVA_NATIVES_LOCK`.
fn attend_player(st: &mut FlirtState, player: usize, now_ms: u64) {
    let ped = st.target_ped;
    let (Some(here), Some(there)) = (entity_world_pos(ped), entity_world_pos(player)) else { return };
    if !st.held || here.dist(there) > FLIRT_ABORT_DIST_M {
        return;
    }
    let moved = st.stood_at.map_or(0.0, |at| at.dist_2d(here));
    let limit = if st.stance == Stance::Turning { TURN_DRIFT_M } else { DRIFT_M };
    let off = degrees_off(entity_yaw(ped), here, there);
    // SAFETY: on the script thread, as said; `hold_target` lets them go again.
    unsafe {
        if st.stepping_ms != 0 {
            let since = now_ms.saturating_sub(st.stepping_ms);
            if since < 400 || (since < STEP_MS && is_script_task_active_locked(ped, WALK_SCRIPT_TASK)) {
                return;
            }
            tracing::info!("intimacy/flirt: the target made room ({:.2} m apart now)", here.dist_2d(there));
            st.stepping_ms = 0;
            (st.stance, st.turns, st.stood_at) = (Stance::Loose, 0, Some(here));
            return;
        }
        if here.dist_2d(there) < CLOSE_M && st.steps < STEPS && !st.fastened {
            st.steps += 1;
            if let Some((to, yaw)) = free_place(here, entity_yaw(ped), there) {
                let begun = task_follow_nav_mesh_to_coord_locked(ped, to, 1.0, -1, 0.25, yaw);
                tracing::info!("intimacy/flirt: the target is {:.2} m close and makes room ({begun})", here.dist_2d(there));
                if begun {
                    st.stepping_ms = now_ms;
                    return;
                }
            }
        }
        let turning = is_script_task_active_locked(ped, TURN_SCRIPT_TASK) || is_script_task_active_locked(ped, WALK_SCRIPT_TASK);
        if moved > limit && !st.fastened {
            st.stopped += 1;
            tracing::info!(
                "intimacy/flirt: the target walked on ({moved:.1} m, {:?}, turning={turning}, {off:.0} degrees off) and is stopped, time {}",
                st.stance, st.stopped
            );
            clear_ped_tasks_immediately_real_locked(ped, true);
            st.stood_at = Some(here);
            st.stance = Stance::Loose;
            st.last_face_ms = now_ms;
            if st.stopped > STOPS {
                freeze_entity_locked(ped, true);
                st.fastened = true;
            }
            return;
        }
        let Some(mut next) = next_stance(st.stance, off, turning, now_ms.saturating_sub(st.last_face_ms), st.turns) else { return };
        if st.fastened {
            // (Fastened, they could only step on the spot.)
            next = Stance::Standing;
            if st.stance == next && now_ms.saturating_sub(st.last_face_ms) < STAND_REFRESH_MS {
                return;
            }
        }
        if next != st.stance {
            tracing::info!("intimacy/flirt: the target goes from {:?} to {next:?} ({off:.0} degrees off, turning={turning})", st.stance);
            st.stood_at = Some(here);
        }
        match next {
            Stance::Turning => {
                // (Passers-by did not obey the order to turn. A step to the player turns them as well.)
                // (But never closer to somebody who is close already.)
                let step = if st.turns % 2 != 0 {
                    None
                } else if here.dist_2d(there) < TOWARDS_M {
                    free_place(here, entity_yaw(ped), there)
                } else {
                    step_to_player(here, there)
                        .and_then(|(to, yaw)| crate::rva::probe_clear_floor(to.x, to.y, here.z).map(|floor| (floor, yaw)))
                };
                st.turns += 1;
                tracing::info!("intimacy/flirt: turn {} ({off:.0} degrees off), by a step: {}", st.turns, step.is_some());
                match step {
                    Some((to, yaw)) => task_follow_nav_mesh_to_coord_locked(ped, to, 1.0, 3_000, 0.25, yaw),
                    None => task_turn_ped_to_face_entity_locked(ped, player, FACE_HOLD_TASK_MS),
                }
            }
            _ => {
                if off <= 45.0 {
                    st.turns = 0;
                }
                task_stand_still_locked(ped, STAND_TASK_MS)
            }
        };
        st.stance = next;
        st.last_face_ms = now_ms;
    }
}

/// Each frame: the sign over the head of whoever the player flirts with.
pub fn tick_marker(hidden: bool) {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    let Ok(st) = STATE.try_lock() else { return };
    let talking = matches!(st.phase, FlirtPhase::Choosing { .. } | FlirtPhase::Reacting { .. })
        && is_ped_live(st.target_ped)
        && entity_handle(st.target_ped) == Some(st.target_handle);
    if talking && !hidden {
        toji_ui::set_marker(crate::quick::over_the_head(st.target_ped));
        SHOWN.store(true, Ordering::Relaxed);
    } else if SHOWN.swap(false, Ordering::Relaxed) {
        toji_ui::set_marker(None);
    }
}

// ============================================================================
// Runtime State Machine
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct PendingAnim {
    ped: usize,
    dict: &'static str,
    clip: &'static str,
    dict_hash: u32,
    clip_hash: u32,
    requested: bool,
    dispatched: bool,
    attempts: u8,
}

impl PendingAnim {
    fn new(ped: usize, dict: &'static str, clip: &'static str) -> Self {
        Self {
            ped,
            dict,
            clip,
            dict_hash: joaat32(dict),
            clip_hash: joaat32(clip),
            requested: false,
            dispatched: false,
            attempts: 18,
        }
    }
}

/// The player winning the target over after a first no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chat {
    interest: u8,
    /// Bit per chat line already used.
    used: u32,
    line: usize,
    /// Which button holds the fitting reply this round.
    right_is_accept: bool,
    pair: Pair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatResult {
    Continue,
    Won,
    Lost,
}

impl Chat {
    fn new(diff: FlirtDifficulty, opener: FlirtApproach, pair: Pair) -> Self {
        let interest = if opener == FlirtApproach::Bold || diff == FlirtDifficulty::Hard { 1 } else { 2 };
        Self { interest, used: 0, line: 0, right_is_accept: true, pair }
    }

    fn lines(&self) -> &'static [ChatLine] {
        self.pair.lines().chat
    }

    /// Picks the target's next line. `false` when there is nothing left to say.
    fn next_round(&mut self, roll: u32) -> bool {
        let left: Vec<usize> = (0..self.lines().len()).filter(|&i| self.used & (1 << i) == 0).collect();
        if left.is_empty() {
            return false;
        }
        self.line = left[(roll / 2) as usize % left.len()];
        self.used |= 1 << self.line;
        self.right_is_accept = roll % 2 == 0;
        true
    }

    fn answer(&mut self, approach: FlirtApproach) -> (bool, ChatResult) {
        let right = (approach == FlirtApproach::Smooth) == self.right_is_accept;
        self.interest = if right { self.interest.saturating_add(1) } else { self.interest.saturating_sub(1) };
        let result = match self.interest {
            0 => ChatResult::Lost,
            CHAT_INTEREST_GOAL.. => ChatResult::Won,
            _ => ChatResult::Continue,
        };
        (right, result)
    }

    fn title(&self) -> &'static CStr {
        match self.interest {
            0 | 1 => c"INTEREST 1 / 4",
            2 => c"INTEREST 2 / 4",
            _ => c"INTEREST 3 / 4",
        }
    }

    fn open(&self) {
        let l = &self.lines()[self.line];
        let (accept, option) = if self.right_is_accept { (l.right, l.wrong) } else { (l.wrong, l.right) };
        crate::native_ui::open_flirt_chat_modal(self.title(), l.says, accept, option);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlirtPhase {
    Idle,
    /// A woman in a club is walking over to approach Jason on her own initiative.
    Approaching {
        started_ms: u64,
    },
    /// Native 3-choice `ModalDialogFeed` is open while Jason & the woman face each other.
    Choosing {
        started_ms: u64,
    },
    /// Reaction animation + native speech playing; transitions to `bootycall` adoption or walk-away.
    Reacting {
        accepted: bool,
        started_ms: u64,
    },
}

pub(super) struct CooldownList {
    entries: Vec<(u32, u64)>, // (entity_handle, expires_at_ms)
}

impl CooldownList {
    pub(super) const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    pub(super) fn is_cooled_down(&mut self, handle: u32, now_ms: u64) -> bool {
        self.entries.retain(|&(_, exp)| exp > now_ms);
        self.entries.iter().any(|&(h, _)| h == handle)
    }

    pub(super) fn record(&mut self, handle: u32, now_ms: u64) {
        self.entries.retain(|&(h, exp)| h != handle && exp > now_ms);
        if self.entries.len() >= 32 {
            self.entries.remove(0);
        }
        self.entries.push((handle, now_ms.saturating_add(REJECT_COOLDOWN_MS)));
    }
}

/// Somebody who is to stay peaceful: the player looks at them with the focus button, bare-handed,
/// or talks to them.
#[derive(Clone, Copy)]
struct Calmed {
    ped: usize,
    handle: u32,
    /// Told to ignore what goes on around.
    told: bool,
    /// The side they are on otherwise, while the talk has them on nobody's; 0: untouched.
    side: u32,
    /// How often they were kept from attacking in this talk.
    stopped: u8,
}

/// Whether who is looked at is to stay calm: not with a weapon in the player's hand, nor in a fight.
fn stays_calm(armed: bool, fight: bool) -> bool {
    !armed && !fight
}

/// The talk begins: until `let_react` the target is on nobody's side and minds nothing.
/// Script thread under `RVA_NATIVES_LOCK`.
fn make_peace(st: &mut FlirtState) {
    let (ped, handle) = (st.target_ped, st.target_handle);
    if st.calmed.is_some_and(|c| (c.ped, c.handle) != (ped, handle)) {
        let_react(st);
    }
    if !is_ped_live(ped) || entity_handle(ped) != Some(handle) {
        return;
    }
    let mut c = st.calmed.unwrap_or(Calmed { ped, handle, told: false, side: 0, stopped: 0 });
    // SAFETY: on the script thread, as said.
    unsafe {
        c.told = set_ped_blocking_non_temp_events_locked(ped, true);
        if c.side == 0
            && let Some(side) = ped_relationship_group_hash(ped).filter(|&g| g != 0 && g != REL_GROUP_TAXI_DRIVER)
            && set_ped_relationship_group_hash_locked(ped, REL_GROUP_TAXI_DRIVER, true)
        {
            c.side = side;
        }
        natives::keep_calm();
    }
    tracing::info!("intimacy/flirt: ped={ped:#x} is peaceful while the talk lasts (told={}, side={:#x})", c.told, c.side);
    st.calmed = Some(c);
}

/// Whoever the player looks at does not get angry at once. Script thread under `RVA_NATIVES_LOCK`.
fn keep_calm(st: &mut FlirtState, focused: Option<&focus::Target>) {
    let target = focused.filter(|t| {
        st.focus_requested && active_protagonist().is_some_and(|f| may_talk_to(f, t.ped)) && !is_ped_dead_or_dying(t.ped)
    });
    if st.calmed.is_some_and(|c| target.is_none_or(|t| (t.ped, t.handle) != (c.ped, c.handle))) {
        let_react(st);
    }
    let Some(t) = target else { return };
    let new = st.calmed.is_none();
    let mut c = st.calmed.unwrap_or(Calmed { ped: t.ped, handle: t.handle, told: false, side: 0, stopped: 0 });
    // SAFETY: on the script thread, as said.
    unsafe {
        let Some(me) = entity_to_ref16_locked(t.player) else { return };
        let (armed, fight) = (natives::armed(me.0), natives::in_melee(me.0) || aggressive(t.ped));
        let calm = stays_calm(armed, fight);
        if new {
            tracing::info!("intimacy/flirt: looking at ped={:#x} (armed={armed}, fight={fight}, stays calm={calm})", t.ped);
        }
        if calm {
            natives::keep_calm();
        }
        if c.told != calm {
            c.told = set_ped_blocking_non_temp_events_locked(c.ped, calm) && calm;
        }
    }
    st.calmed = Some(c);
}

/// The player looks away, or the talk is over: from now on they react as always.
/// Script thread under `RVA_NATIVES_LOCK`.
fn let_react(st: &mut FlirtState) {
    let Some(c) = st.calmed.take() else { return };
    if !is_ped_live(c.ped) || entity_handle(c.ped) != Some(c.handle) {
        return;
    }
    // SAFETY: on the script thread, as said.
    unsafe {
        // (Not if somebody else gave them another side since.)
        if c.side != 0 && ped_relationship_group_hash(c.ped) == Some(REL_GROUP_TAXI_DRIVER) {
            let _ = set_ped_relationship_group_hash_locked(c.ped, c.side, true);
        }
        if c.told && crate::bootycall::active_companion_ped() != Some(c.ped) {
            // (Once more, so that nothing from the talk is left for them to be angry about.)
            set_ped_blocking_non_temp_events_locked(c.ped, true);
            set_ped_blocking_non_temp_events_locked(c.ped, false);
        }
    }
}

struct FlirtState {
    calmed: Option<Calmed>,
    phase: FlirtPhase,
    focus_requested: bool,
    /// When the start key asked for a talk, 0: not.
    talk_ms: u64,
    /// After a yes OStimGTA begins.
    opens: bool,
    prompt_handle: Option<u32>,
    target_ped: usize,
    target_handle: u32,
    target_club: Option<&'static str>,
    pending_approach: Option<FlirtApproach>,
    pending_abort: bool,
    roll_counter: u64,
    player_anim: Option<PendingAnim>,
    target_anim: Option<PendingAnim>,
    chat: Option<Chat>,
    cooldowns: CooldownList,
    flirter: ActiveProtagonist,
    /// The one who is talked to is a man.
    him: bool,
    /// Last time the target was told to face the player.
    last_face_ms: u64,
    /// The target was told to ignore what goes on around.
    held: bool,
    /// Where the target stood as it was stopped, and whether it is fastened there.
    stood_at: Option<Vec3>,
    stopped: u8,
    fastened: bool,
    stance: Stance,
    turns: u8,
    /// Since when the target makes room for the player (0: not), and how often they did.
    stepping_ms: u64,
    steps: u8,
    /// Where the target was busy with something before the talk, and since when they get up from it.
    before: Option<crate::seat::Place>,
    rising: Option<u64>,
    /// The target says nothing of their own.
    hushed: bool,
    last_trouble_ms: u64,
    last_block_reason: Option<&'static str>,
    ambient_initiated: bool,
    ambient: crate::ambient::Schedule,
    ambient_last_cmd_ms: u64,
}

impl FlirtState {
    const fn new() -> Self {
        Self {
            calmed: None,
            phase: FlirtPhase::Idle,
            focus_requested: false,
            talk_ms: 0,
            opens: false,
            prompt_handle: None,
            target_ped: 0,
            target_handle: 0,
            target_club: None,
            pending_approach: None,
            pending_abort: false,
            roll_counter: 0,
            player_anim: None,
            target_anim: None,
            chat: None,
            cooldowns: CooldownList::new(),
            flirter: ActiveProtagonist::Jason,
            him: false,
            last_face_ms: 0,
            held: false,
            stood_at: None,
            stopped: 0,
            fastened: false,
            stance: Stance::Loose,
            turns: 0,
            stepping_ms: 0,
            steps: 0,
            before: None,
            rising: None,
            hushed: false,
            last_trouble_ms: 0,
            last_block_reason: None,
            ambient_initiated: false,
            ambient: crate::ambient::Schedule::new(),
            ambient_last_cmd_ms: 0,
        }
    }

    /// Something is to be taken back once the player looks away.
    fn looks(&self) -> bool {
        self.prompt_handle.is_some() || self.calmed.is_some()
    }

    fn set_phase(&mut self, phase: FlirtPhase) {
        self.phase = phase;
        IN_PROGRESS.store(phase != FlirtPhase::Idle, Ordering::Release);
    }
}

static STATE: Mutex<FlirtState> = Mutex::new(FlirtState::new());

pub fn is_in_progress() -> bool {
    IN_PROGRESS.load(Ordering::Acquire)
}

pub fn request_abort(reason: &str) {
    if let Ok(mut st) = STATE.lock() {
        let busy = st.phase != FlirtPhase::Idle || st.looks() || st.focus_requested;
        if busy {
            st.pending_abort = true;
            st.focus_requested = false;
            st.pending_approach = None;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
            tracing::info!("intimacy/flirt: abort requested ({reason})");
        }
    }
}

/// Frame-tick entry (called from `lib.rs::tick_frame` on every camera frame).
/// Publish manual focus eligibility. Only NPC-initiated approaches use a proximity scan.
pub fn tick_frame(foreground: bool, game_paused: bool, scene_active: bool) {
    let now = crate::now_ms();
    if !crate::is_enabled() || !is_enabled() {
        if HAS_SCRIPT_WORK.load(Ordering::Acquire) {
            request_abort("mod or flirt disabled");
        }
        return;
    }

    let patron_busy = crate::strip_club::patron_private_dance_active();
    let Ok(mut st) = STATE.try_lock() else { return };

    // Always consume any pending native flirt modal choice first so it never lingers.
    if matches!(st.phase, FlirtPhase::Choosing { .. }) {
        if let Some(approach) = crate::native_ui::take_flirt_choice() {
            st.pending_approach = Some(approach);
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
            tracing::info!("intimacy/flirt: player chose approach {approach:?}");
        }
    }

    st.focus_requested = false;
    if !foreground || game_paused || scene_active {
        if st.looks() {
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
        return;
    }

    let Some(player) = local_player_ped().filter(|&p| is_ped_live(p)) else {
        if st.phase != FlirtPhase::Idle || st.looks() {
            st.pending_abort = true;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
        return;
    };

    // Free-roam on-foot feature for Jason or Lucia when no companion is already active.
    let flirter = active_protagonist();
    let is_lucia = flirter == Some(ActiveProtagonist::Lucia);
    let block_reason = [
        ("not Jason/Lucia", flirter.is_none()),
        ("protagonist switched", st.phase != FlirtPhase::Idle && flirter != Some(st.flirter)),
        ("dancing or soliciting", is_lucia && crate::escort::is_active_dance_or_solicit_fast()),
        ("on club shift", is_lucia && crate::strip_club::is_on_shift()),
        ("on mission", is_on_mission()),
        ("player dead", is_ped_dead_or_dying(player)),
        ("in vehicle", ped_current_vehicle(player).is_some()),
        ("phone open", is_cellphone_active()),
        ("companion active", crate::bootycall::active_companion_ped().is_some()),
        ("patron private dance", patron_busy),
    ]
    .into_iter()
    .find_map(|(reason, blocked)| blocked.then_some(reason));
    if st.last_block_reason != block_reason {
        st.last_block_reason = block_reason;
        tracing::info!("intimacy/flirt: blocked by {block_reason:?}");
    }

    if block_reason.is_some() {
        if st.phase != FlirtPhase::Idle || st.looks() {
            st.pending_abort = true;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
        return;
    }

    if st.phase != FlirtPhase::Idle {
        // Active Approaching / Choosing / Reacting phases run on script thread.
        let max_abort_dist = if matches!(st.phase, FlirtPhase::Approaching { .. }) {
            AMBIENT_APPROACH_ABORT_DIST_M
        } else {
            FLIRT_ABORT_DIST_M
        };
        if let (Some(ppos), Some(tpos)) = (entity_world_pos(player), entity_world_pos(st.target_ped)) {
            if ppos.dist(tpos) > max_abort_dist || !is_ped_live(st.target_ped) || is_ped_dead_or_dying(st.target_ped) {
                if !st.pending_abort {
                    tracing::info!("intimacy/flirt: target lost (dist={:.1}m, phase={:?}) -> abort", ppos.dist(tpos), st.phase);
                }
                st.pending_abort = true;
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
        } else {
            st.pending_abort = true;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
        return;
    }

    let modal = crate::native_ui::is_modal_open();
    st.focus_requested = !modal && focus::held();
    if st.pending_abort || st.focus_requested || st.looks() {
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
        return;
    }
    if modal || is_lucia || !crate::ambient::enabled() {
        return;
    }
    let Some(ppos) = entity_world_pos(player) else { return };
    let FlirtState { ambient, cooldowns, .. } = &mut *st;
    let Some(candidate) = ambient.poll(now, ActiveProtagonist::Jason, player, ppos, cooldowns) else { return };
    st.target_ped = candidate.ped;
    st.target_handle = candidate.handle;
    st.target_club = candidate.club;
    st.flirter = ActiveProtagonist::Jason;
    st.him = false;
    st.ambient_initiated = true;
    st.ambient_last_cmd_ms = 0;
    st.set_phase(FlirtPhase::Approaching { started_ms: now });
    HAS_SCRIPT_WORK.store(true, Ordering::Release);
}

unsafe fn pump_anim_req_locked(req_opt: &mut Option<PendingAnim>) {
    let Some(req) = req_opt.as_mut() else { return };
    if req.dispatched {
        return;
    }
    if !is_ped_live(req.ped) || req.attempts == 0 {
        *req_opt = None;
        return;
    }
    req.attempts -= 1;
    unsafe {
        if !does_anim_dict_exist_locked(req.dict_hash) {
            tracing::warn!("intimacy/flirt: anim dict '{}' ({:#x}) not found", req.dict, req.dict_hash);
            *req_opt = None;
            return;
        }
        if !req.requested {
            request_anim_dict_locked(req.dict_hash);
            req.requested = true;
        }
        if !has_anim_dict_loaded_locked(req.dict_hash) {
            return;
        }
        let clip_ptr = get_anim_clip_locked(req.dict_hash, req.clip_hash);
        if clip_ptr == 0 {
            tracing::warn!(
                "intimacy/flirt: anim clip '{}' ({:#x}) not found in '{}'",
                req.clip,
                req.clip_hash,
                req.dict
            );
            *req_opt = None;
            return;
        }
        // Full-clip (`-1`), non-looping (`flags1 = 0`), primary standing (`flags2 = 0`), smooth 0.25 s blend.
        let task_ptr = task_scripted_anim_locked(req.ped, req.dict_hash, req.clip_hash, -1, 0, 0, 0.25, 0.25);
        tracing::info!(
            "intimacy/flirt: dispatched native anim '{}:{}' on ped={:#x} (ok={})",
            req.dict,
            req.clip,
            req.ped,
            task_ptr.is_some()
        );
        req.dispatched = true;
    }
}

fn finish_cleanup_locked(st: &mut FlirtState, clear_protection: bool) {
    let_react(st);
    hold_target(st, false);
    // (Whoever comes along with the player keeps the protection.)
    crate::company::part(st.target_ped, clear_protection, crate::now_ms());
    if let Some(home) = st.before.take().filter(|_| clear_protection) {
        crate::seat::go_back(st.target_ped, st.target_handle, home, crate::now_ms());
    }
    st.focus_requested = false;
    (st.talk_ms, st.opens) = (0, false);
    st.prompt_handle = None;
    if clear_protection {
        crate::undress::set_protected_companion_ped(0);
    }
    if matches!(st.phase, FlirtPhase::Choosing { .. }) {
        crate::native_ui::cancel_offer_modal(false);
    }
    if st.ambient_initiated {
        tracing::info!("intimacy/ambient: released club approach handle={:#x} phase={:?}", st.target_handle, st.phase);
    }
    // A chat that ends without a yes, however it ended, is a no for now.
    if st.chat.take().is_some() {
        let handle = st.target_handle;
        st.cooldowns.record(handle, crate::now_ms());
    }
    st.set_phase(FlirtPhase::Idle);
    st.target_ped = 0;
    st.target_handle = 0;
    st.target_club = None;
    st.pending_approach = None;
    st.pending_abort = false;
    st.player_anim = None;
    st.target_anim = None;
    st.ambient_initiated = false;
    st.ambient_last_cmd_ms = 0;
}

/// Stops the target and opens the first question. `opens`: OStimGTA begins after a yes.
/// Script thread under `RVA_NATIVES_LOCK`.
fn begin_talk(st: &mut FlirtState, who: &focus::Target, flirter: ActiveProtagonist, opens: bool, now_ms: u64) {
    let focus::Target { player, ped: target, handle } = *who;
    st.focus_requested = false;
    st.target_ped = target;
    st.target_handle = handle;
    st.flirter = flirter;
    st.him = is_ped_male_human(target);
    st.ambient_initiated = false;
    st.opens = opens;
    crate::undress::set_protected_companion_ped(target);
    // SAFETY: on the script thread, as said.
    unsafe {
        st.before = crate::seat::place_of(target);
        if st.before.is_some() {
            // (Whoever sits beside them stays seated.)
            crate::seat::get_up(target);
        } else {
            crate::company::meet(target, player, now_ms);
            // (The walk itself, not only what is done beside it: they stand still at once.)
            clear_ped_tasks_immediately_real_locked(target, true);
        }
        hold_target(st, true);
        st.rising = st.before.map(|_| now_ms);
        // (The target is told to turn at the next look, once the walk is really over.)
        let _ = task_turn_ped_to_face_entity_locked(player, target, 2500);
        st.last_face_ms = now_ms;
    }
    let is_club = st.target_club.is_some();
    crate::native_ui::open_flirt_choice_modal(is_club, st.target_club, st.him, false);
    st.set_phase(FlirtPhase::Choosing { started_ms: now_ms });
    tracing::info!(
        "intimacy/flirt: started interaction with ped={target:#x} (handle={handle:#x}, club={:?}, flirter={flirter:?}, with a man={}, by the start key={opens})",
        st.target_club, st.him
    );
}

/// Turns the target to the player. Script thread under `RVA_NATIVES_LOCK`.
unsafe fn face_player_locked(st: &mut FlirtState, player: usize, now_ms: u64) {
    // (Fastened, they could only step on the spot.)
    if st.fastened {
        return;
    }
    // The target can walk away between rounds as well as while a dialog is open.
    let near = entity_world_pos(player)
        .zip(entity_world_pos(st.target_ped))
        .is_some_and(|(p, t)| p.dist(t) <= FLIRT_ABORT_DIST_M);
    if !near {
        return;
    }
    st.last_face_ms = now_ms;
    let hold = if st.ambient_initiated { crate::ambient::COMMAND_MS } else { FACE_HOLD_TASK_MS };
    let _ = unsafe { task_turn_ped_to_face_entity_locked(st.target_ped, player, hold) };
}

/// Called at the main script update barrier under `RVA_NATIVES_LOCK`.
pub unsafe fn pump_script_thread_locked(now_ms: u64, focused: Option<&focus::Target>) {
    let Ok(mut st) = STATE.try_lock() else { return };

    // Atomically pull any native modal choice directly on the script thread too so a choice
    // dispatched between `tick_frame` calls can never be lost as an "external modal dismiss".
    if matches!(st.phase, FlirtPhase::Choosing { .. }) && st.pending_approach.is_none() {
        if let Some(approach) = crate::native_ui::take_flirt_choice() {
            st.pending_approach = Some(approach);
            tracing::info!("intimacy/flirt: player chose approach {approach:?} (script-thread)");
        }
    }

    // (This counts for one frame only, so it is said in every one.)
    if st.held && st.calmed.is_some() {
        unsafe { natives::keep_calm() };
    }

    let immediate = st.phase == FlirtPhase::Idle || st.pending_abort || st.pending_approach.is_some();
    if !immediate && now_ms.saturating_sub(LAST_PUMP_MS.load(Ordering::Relaxed)) < 80 {
        return;
    }
    LAST_PUMP_MS.store(now_ms, Ordering::Relaxed);

    // 0. Abort / disable cleanup
    if st.pending_abort || !crate::is_enabled() || !is_enabled()
        || (st.ambient_initiated && (!crate::ambient::enabled() || crate::is_scene_active()))
    {
        if st.prompt_handle.is_some() && !crate::prompt::hide_flirt_prompt() {
            return;
        }
        let should_clear_prot = crate::bootycall::active_companion_ped().is_none();
        finish_cleanup_locked(&mut st, should_clear_prot);
        HAS_SCRIPT_WORK.store(false, Ordering::Release);
        return;
    }

    // A candidate is only a pointer and generation until this script-thread check.
    // Repeat on every pump, including dialog choices and companion handoff.
    if st.ambient_initiated {
        let handle = st.target_handle;
        if !unsafe { crate::ambient::eligible_locked(ActiveProtagonist::Jason, st.target_ped, handle) } {
            st.ambient.skip(handle, now_ms);
            tracing::info!("intimacy/ambient: skipped ineligible club approach handle={handle:#x}");
            finish_cleanup_locked(&mut st, crate::bootycall::active_companion_ped().is_none());
            HAS_SCRIPT_WORK.store(false, Ordering::Release);
            return;
        }
        if matches!(st.phase, FlirtPhase::Approaching { .. }) && st.ambient_last_cmd_ms == 0 {
            st.ambient.started(now_ms, ActiveProtagonist::Jason);
            crate::undress::set_protected_companion_ped(st.target_ped);
            tracing::info!("intimacy/ambient: started club approach handle={handle:#x}");
        }
    }

    // A despawned NPC's address may already have been reused while the modal was open.
    if st.phase != FlirtPhase::Idle && (!is_ped_live(st.target_ped)
        || entity_handle(st.target_ped) != Some(st.target_handle)
        || is_ped_dead_or_dying(st.target_ped) || ped_current_vehicle(st.target_ped).is_some())
    {
        finish_cleanup_locked(&mut st, true);
        HAS_SCRIPT_WORK.store(false, Ordering::Release);
        return;
    }

    if st.phase != FlirtPhase::Idle && now_ms.saturating_sub(st.last_trouble_ms) >= 250 {
        st.last_trouble_ms = now_ms;
        // (Whoever was just calmed has until the next look to be so.)
        let player = local_player_ped().filter(|&player| !keep_peace(&mut st, player));
        if let Some(why) = player.and_then(|player| trouble(player, st.target_ped)) {
            tracing::info!("intimacy/flirt: ended, {why}");
            st.before = None;
            finish_cleanup_locked(&mut st, true);
            HAS_SCRIPT_WORK.store(false, Ordering::Release);
            return;
        }
    }

    if st.phase == FlirtPhase::Idle {
        keep_calm(&mut st, focused);
    }

    if st.phase == FlirtPhase::Idle && st.talk_ms != 0 {
        if st.prompt_handle.is_some() && !crate::prompt::hide_flirt_prompt() {
            return;
        }
        st.prompt_handle = None;
        let asked = std::mem::take(&mut st.talk_ms);
        HAS_SCRIPT_WORK.store(st.focus_requested, Ordering::Release);
        if now_ms.saturating_sub(asked) > TALK_MS || crate::native_ui::is_modal_open() {
            return;
        }
        if let Some(reason) = st.last_block_reason {
            tracing::info!("intimacy/flirt: no talk by the start key, {reason}");
            crate::undress::request_toast("VELVET", "Not possible right now", 3.0);
            return;
        }
        let Some(flirter) = active_protagonist() else { return };
        match looked_at(&mut st.cooldowns, now_ms) {
            Some(target) => {
                st.target_club = entity_world_pos(target.player).and_then(detect_club_context);
                begin_talk(&mut st, &target, flirter, true, now_ms);
                HAS_SCRIPT_WORK.store(true, Ordering::Release);
            }
            None => crate::opening::nobody_near(),
        }
        return;
    }

    if st.phase == FlirtPhase::Idle {
        let Some(candidate) = focused.filter(|target| {
            st.focus_requested && !crate::native_ui::is_modal_open()
                && eligible_target(target, &mut st.cooldowns, now_ms)
        }) else {
            if st.prompt_handle.is_some() && !crate::prompt::hide_flirt_prompt() {
                return;
            }
            st.prompt_handle = None;
            HAS_SCRIPT_WORK.store(st.focus_requested, Ordering::Release);
            return;
        };
        let focus::Target { player, handle, .. } = *candidate;
        let Some(flirter) = active_protagonist() else { return };
        let changed = st.prompt_handle != Some(handle);
        if changed {
            st.target_club = entity_world_pos(player).and_then(detect_club_context);
        }
        let Some(pressed) = crate::prompt::update_flirt_prompt(st.target_club, changed, now_ms) else {
            return;
        };
        st.prompt_handle = Some(handle);
        if !pressed {
            return;
        }
        st.prompt_handle = None;
        if !candidate.is_current() {
            return;
        }
        begin_talk(&mut st, candidate, flirter, false, now_ms);
        return;
    }

    // 2. Process chosen approach from native `ModalDialogFeed`
    if let Some(approach) = st.pending_approach.take() {
        hush(&mut st, false);
        let player = match local_player_ped().filter(|&p| is_ped_live(p)) {
            Some(p) => p,
            None => {
                finish_cleanup_locked(&mut st, true);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
                return;
            }
        };
        let target = st.target_ped;
        if approach == FlirtApproach::WalkAway
            || !is_ped_live(target)
            || is_ped_dead_or_dying(target)
            || entity_handle(target) != Some(st.target_handle)
        {
            if is_ped_live(target) && entity_handle(target) == Some(st.target_handle) && !is_ped_dead_or_dying(target) {
                if st.ambient_initiated {
                    let handle = st.target_handle;
                    st.cooldowns.record(handle, now_ms);
                    // (She came over and is turned down: she says what she thinks of it.)
                    crate::audio::request_ambient_speech(target, &[CTX_GENERIC_CURSE_HIGH, CTX_GET_LOST, CTX_GENERIC_SHOCKED]);
                } else {
                    hold_target(&mut st, false);
                    // (Whoever was busy with something goes back to it.)
                    if st.before.is_none() {
                        unsafe { task_wander_standard_locked(target, DEFAULT_NAVMESH_FINAL_HEADING, 0) };
                    }
                }
            }
            finish_cleanup_locked(&mut st, true);
            HAS_SCRIPT_WORK.store(false, Ordering::Release);
            return;
        }

        let is_club = st.target_club.is_some();
        let pair = Pair { flirter: st.flirter, him: st.him };
        let diff = difficulty_for(st.flirter);
        // Only the opener rolls for acceptance. Chat replies use the interest meter.
        let chat_answer = st.chat.as_mut().map(|c| c.answer(approach));
        let chance = match chat_answer {
            Some((_, ChatResult::Won)) => 100,
            Some(_) => 0,
            None => effective_acceptance_chance_pct(diff, is_club, approach, st.ambient_initiated),
        };
        st.roll_counter = st.roll_counter.wrapping_add(1);
        let roll = roll_0_99(now_ms, st.target_handle, st.roll_counter);
        let accepted = roll < chance;
        let final_no = matches!(chat_answer, Some((_, ChatResult::Lost)));
        if accepted {
            st.chat = None;
        } else if st.chat.is_none() {
            st.chat = Some(Chat::new(diff, approach, pair));
        }

        // Player opener gesture + native greet speech
        let lines = pair.lines();
        let opener_clips = pair.flirter.opener_clips(approach);
        let (opener_dict, opener_clip) = opener_clips[(roll as usize) % opener_clips.len()];
        st.player_anim = Some(PendingAnim::new(player, opener_dict, opener_clip));
        crate::audio::request_ambient_speech(player, &[CTX_GREET_FRIENDLY]);

        if accepted {
            let accept_clips = pair.accept_clips();
            let (reaction_dict, reaction_clip) = accept_clips[(roll as usize) % accept_clips.len()];
            st.target_anim = Some(PendingAnim::new(target, reaction_dict, reaction_clip));
            crate::audio::request_ambient_speech(target, &[CTX_GREET_FRIENDLY]);
            let pool = if is_club { lines.club_accept } else { lines.street_accept };
            let msg = pool[(roll as usize) % pool.len()];
            let title = st.target_club.unwrap_or("VICE CITY FLIRT").to_uppercase();
            let its = crate::opening::takes_over();
            if !its {
                crate::undress::request_date_toast(&title, msg, 6.0);
            } else if !st.opens && !st.ambient_initiated {
                // (It begins right here with the start key, and not at home or in a car.)
                let msg = format!("{} ({})", bbc_mods::lang::tr("They come along with you. Begin with the start key"), crate::quick_start_name());
                crate::undress::request_date_toast(&title, &msg, 5.0);
            }
            crate::haptics::trigger_accent_pulse(0.70);
            crate::trigger_pad_rumble_fallback(110, 120.0);
        } else if !final_no {
            let right = matches!(chat_answer, Some((true, _)));
            let clips = if right { pair.accept_clips() } else { pair.reject_clips() };
            let (reaction_dict, reaction_clip) = clips[(roll as usize) % clips.len()];
            st.target_anim = Some(PendingAnim::new(target, reaction_dict, reaction_clip));
            if right {
                crate::audio::request_ambient_speech(target, &[CTX_GREET_FRIENDLY]);
            }
            let pool = match (chat_answer, approach) {
                (Some((true, _)), _) => lines.chat_right,
                (Some(_), _) => lines.chat_wrong,
                (None, FlirtApproach::Bold) => lines.bold_not_yet,
                (None, _) => lines.not_yet,
            };
            crate::undress::request_toast("FLIRT", pool[(roll as usize) % pool.len()], 2.5);
        } else {
            let reject_clips = pair.reject_clips();
            let (reaction_dict, reaction_clip) = reject_clips[(roll as usize) % reject_clips.len()];
            st.target_anim = Some(PendingAnim::new(target, reaction_dict, reaction_clip));
            // (A no, but not an insult.)
            crate::audio::request_ambient_speech(target, &[CTX_GENERIC_SHOCKED]);
            let pool = if is_club { lines.club_reject } else { lines.street_reject };
            let msg = pool[(roll as usize) % pool.len()];
            let title = if is_club { "REJECTED AT THE CLUB" } else { "REJECTED" };
            crate::undress::request_toast(title, msg, 4.5);
        }

        tracing::info!(
            "intimacy/flirt: roll={roll} vs chance={chance}% ({diff:?}, is_club={is_club}, approach={approach:?}) -> accepted={accepted} (ped={target:#x}, chat={:?}, initiated_by_her={})",
            st.chat, st.ambient_initiated
        );
        st.set_phase(FlirtPhase::Reacting { accepted, started_ms: now_ms });
        return;
    }

    // 3. Advance active phase
    match st.phase {
        FlirtPhase::Idle => return,
        FlirtPhase::Approaching { started_ms } => {
            let player = match local_player_ped().filter(|&p| is_ped_live(p)) {
                Some(p) => p,
                None => {
                    finish_cleanup_locked(&mut st, true);
                    HAS_SCRIPT_WORK.store(false, Ordering::Release);
                    return;
                }
            };
            let target = st.target_ped;
            let (Some(ppos), Some(tpos)) = (entity_world_pos(player), entity_world_pos(target)) else {
                finish_cleanup_locked(&mut st, true);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
                return;
            };
            let dist = ppos.dist_2d(tpos);
            let elapsed = now_ms.saturating_sub(started_ms);
            if dist > AMBIENT_APPROACH_ABORT_DIST_M || elapsed >= AMBIENT_APPROACH_TIMEOUT_MS {
                tracing::info!(
                    "intimacy/flirt: ambient woman approach timed out/aborted (dist={dist:.1}m, elapsed={elapsed}ms)"
                );
                finish_cleanup_locked(&mut st, true);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
                return;
            }
            if dist <= 3.6 && !crate::native_ui::is_modal_open() {
                // Don't interrupt the player's input to force a turn.
                unsafe {
                    let _ = task_turn_ped_to_face_entity_locked(target, player, crate::ambient::COMMAND_MS);
                }
                st.last_face_ms = now_ms;
                hold_target(&mut st, true);
                crate::native_ui::open_flirt_choice_modal(true, st.target_club, st.him, true);
                st.set_phase(FlirtPhase::Choosing { started_ms: now_ms });
                tracing::info!(
                    "intimacy/flirt: ambient woman reached Jason (ped={target:#x}, handle={:#x}, club={:?}) -> modal",
                    st.target_handle,
                    st.target_club
                );
                return;
            }
            if st.ambient_last_cmd_ms == 0 || now_ms.saturating_sub(st.ambient_last_cmd_ms) >= 1_200 {
                let Some((wpos, wyaw)) = crate::ambient::walk_target(ppos, tpos, crate::rva::probe_clear_floor) else {
                    tracing::warn!("intimacy/flirt: no clear approach floor near {ppos:?}, NPC at {tpos:?}");
                    finish_cleanup_locked(&mut st, true);
                    HAS_SCRIPT_WORK.store(false, Ordering::Release);
                    return;
                };
                let ok = unsafe {
                    task_follow_nav_mesh_to_coord_locked(target, wpos, 1.25, -1, 1.5, wyaw)
                };
                if !ok {
                    finish_cleanup_locked(&mut st, true);
                    HAS_SCRIPT_WORK.store(false, Ordering::Release);
                    return;
                }
                if st.ambient_last_cmd_ms == 0 {
                    crate::undress::request_date_toast("SHE'S INTERESTED", "A woman is walking over to you...", 3.0);
                }
                st.ambient_last_cmd_ms = now_ms;
            }
        }
        FlirtPhase::Choosing { started_ms } => {
            if let Some(player) = local_player_ped().filter(|&p| is_ped_live(p)) {
                hush(&mut st, true);
                let rises = still_rising(&mut st, now_ms);
                if !rises {
                    drop_guard(st.target_ped, st.target_handle);
                }
                if rises {
                    // (They are left to it.)
                } else if !st.ambient_initiated {
                    attend_player(&mut st, player, now_ms);
                } else {
                    if now_ms.saturating_sub(st.last_face_ms) >= 1_200 {
                        unsafe { face_player_locked(&mut st, player, now_ms) };
                    }
                    keep_in_place(&mut st, player, now_ms);
                }
            }
            // Allow 600 ms grace for `post_modal_dialog_locked` to open before checking external dismiss.
            if now_ms.saturating_sub(started_ms) >= 600
                && !crate::native_ui::is_modal_open()
                && st.pending_approach.is_none()
            {
                finish_cleanup_locked(&mut st, true);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
            }
        }
        FlirtPhase::Reacting { accepted, started_ms } => {
            unsafe {
                pump_anim_req_locked(&mut st.player_anim);
            }
            // (An answer before they stand: they react once they do.)
            if still_rising(&mut st, now_ms) {
                st.set_phase(FlirtPhase::Reacting { accepted, started_ms: now_ms });
                return;
            }
            unsafe { pump_anim_req_locked(&mut st.target_anim) };
            let dur = if accepted {
                REACTION_ACCEPT_DURATION_MS
            } else if st.chat.is_some_and(|c| c.interest > 0) {
                1_200
            } else {
                REACTION_REJECT_DURATION_MS
            };
            if now_ms.saturating_sub(started_ms) >= dur {
                let target = st.target_ped;
                let handle = st.target_handle;
                let club = st.target_club;
                let alive = is_ped_live(target) && entity_handle(target) == Some(handle);
                // The last round's dialog may still be closing.
                if !accepted && st.chat.is_some() && crate::native_ui::is_modal_open() && now_ms.saturating_sub(started_ms) < dur + 2_000 {
                    return;
                }
                if !accepted && alive && !crate::native_ui::is_modal_open() {
                    st.roll_counter = st.roll_counter.wrapping_add(1);
                    let roll = roll_0_99(now_ms, handle, st.roll_counter);
                    if let Some(mut chat) = st.chat.filter(|c| c.interest > 0) {
                        if chat.next_round(roll) {
                            st.chat = Some(chat);
                            // (They may have moved about in their answer.)
                            st.stance = Stance::Loose;
                            st.turns = 0;
                            st.stood_at = entity_world_pos(target);
                            chat.open();
                            st.player_anim = None;
                            st.target_anim = None;
                            st.set_phase(FlirtPhase::Choosing { started_ms: now_ms });
                            return;
                        }
                    }
                }
                if accepted && alive {
                    let display_name = match club {
                        Some(_) => "Club Date",
                        None => "Vice City Date",
                    };
                    // Keep protection active across handoff to `bootycall::request_adopt_live_companion`!
                    // (Who came over by herself begins with a kiss, where OStimGTA is there.)
                    let kiss = st.ambient_initiated;
                    let opens = st.opens || (kiss && crate::opening::takes_over());
                    finish_cleanup_locked(&mut st, false);
                    crate::bootycall::request_adopt_live_companion(target, display_name, club.is_some());
                    if opens {
                        crate::opening::begin_with(target, kiss);
                    }
                    tracing::info!(
                        "intimacy/flirt: reaction complete -> handed ped={target:#x} to bootycall as '{display_name}'"
                    );
                } else {
                    if !st.ambient_initiated && is_ped_live(target) && entity_handle(target) == Some(handle) {
                        hold_target(&mut st, false);
                        unsafe {
                            clear_ped_tasks_real_locked(target);
                            if st.before.is_none() {
                                let _ = task_wander_standard_locked(target, DEFAULT_NAVMESH_FINAL_HEADING, 0);
                            }
                        }
                    }
                    finish_cleanup_locked(&mut st, true);
                }
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIRS: [Pair; 4] = [
        Pair { flirter: ActiveProtagonist::Jason, him: false },
        Pair { flirter: ActiveProtagonist::Jason, him: true },
        Pair { flirter: ActiveProtagonist::Lucia, him: false },
        Pair { flirter: ActiveProtagonist::Lucia, him: true },
    ];

    #[test]
    fn two_of_one_gender_do_not_hear_lines_for_the_other() {
        let said = |pair: Pair| {
            let l = pair.lines();
            let mut all: Vec<String> = [l.club_accept, l.street_accept, l.club_reject, l.street_reject, l.bold_not_yet, l.not_yet, l.chat_right, l.chat_wrong]
                .concat().into_iter().map(str::to_lowercase).collect();
            for c in l.chat {
                all.extend([c.says, c.right, c.wrong].map(|s| s.to_str().unwrap().to_lowercase()));
            }
            all.join("\n")
        };
        let (men, women) = (said(PAIRS[1]), said(PAIRS[2]));
        for word in ["she", "her", "lady", "mami", "papi", "girl", "women", "sweetheart"] {
            assert!(!men.split(|c: char| !c.is_alphabetic()).any(|w| w == word), "{word}");
        }
        for word in ["big guy", "when guys", "my boys"] {
            assert!(!women.contains(word), "{word}");
        }
    }

    #[test]
    fn being_looked_at_is_fine_without_a_weapon() {
        assert!(stays_calm(false, false));
        assert!(!stays_calm(true, false) && !stays_calm(false, true));
    }

    #[test]
    fn who_is_at_the_edge_of_the_picture_is_not_meant() {
        assert_eq!(off_the_middle(-0.2), Some(0.2));
        assert!(off_the_middle(0.75).is_some() && off_the_middle(0.8).is_none() && off_the_middle(f32::NAN).is_none());
    }

    #[test]
    fn club_arch_keys_match_verified_interiors() {
        assert_eq!(club_name_for_arch_key(0xA759_5277_6FFE_DEE3), Some("Jack of Hearts"));
        assert_eq!(club_name_for_arch_key(0xCE36_ABD4_777C_722A), Some("Jack of Hearts"));
        assert_eq!(club_name_for_arch_key(0xCB58_FA30_4711_DF48), Some("Delights Cabaret"));
        assert_eq!(club_name_for_arch_key(0x86D1_0D9D_9B90_027C), Some("Delights Cabaret"));
        assert_eq!(club_name_for_arch_key(0xB72C_8E35_42D5_07EE), Some("NINE1NINE"));
        assert_eq!(club_name_for_arch_key(0x502E_30B4_2CAB_728D), Some("NINE1NINE"));
        assert_eq!(club_name_for_arch_key(0x9121_A41E_2241_A178), Some("The Vault"));
        assert_eq!(club_name_for_arch_key(0xD808_06E8_9B85_D648), Some("Doigt d'Or"));
        assert_eq!(club_name_for_arch_key(0x5A92_3C16_08FC_EFB5), Some("Vice Strip Club"));
        assert_eq!(club_name_for_arch_key(0), None);
        assert_eq!(club_name_for_arch_key(0x1234_5678), None);
    }

    #[test]
    fn acceptance_curve_favors_clubs_and_smooth_approach() {
        for diff in [FlirtDifficulty::Normal, FlirtDifficulty::Easy, FlirtDifficulty::Hard] {
            let cs = acceptance_chance_pct(diff, true, FlirtApproach::Smooth);
            let cb = acceptance_chance_pct(diff, true, FlirtApproach::Bold);
            let ss = acceptance_chance_pct(diff, false, FlirtApproach::Smooth);
            let sb = acceptance_chance_pct(diff, false, FlirtApproach::Bold);
            assert!(cs > cb, "club smooth ({cs}) > club bold ({cb})");
            assert!(ss > sb, "street smooth ({ss}) > street bold ({sb})");
            assert!(cs > ss, "club ({cs}) > street ({ss})");
            assert!(cb > sb, "club bold ({cb}) > street bold ({sb})");
        }
        assert_eq!(acceptance_chance_pct(FlirtDifficulty::AlwaysYes, false, FlirtApproach::Bold), 100);
        assert_eq!(acceptance_chance_pct(FlirtDifficulty::AlwaysYes, true, FlirtApproach::WalkAway), 0);
    }

    #[test]
    fn cancelled_approach_forgets_target_and_pending_choice() {
        let mut st = FlirtState::new();
        st.phase = FlirtPhase::Approaching { started_ms: 100 };
        st.target_ped = 123;
        st.target_handle = 42;
        st.pending_approach = Some(FlirtApproach::Bold);
        st.ambient_initiated = true;
        st.ambient_last_cmd_ms = 120;
        finish_cleanup_locked(&mut st, true);
        assert_eq!(st.phase, FlirtPhase::Idle);
        assert_eq!((st.target_ped, st.target_handle, st.ambient_last_cmd_ms), (0,0,0));
        assert!(st.pending_approach.is_none() && !st.ambient_initiated);
    }

    #[test]
    fn ambient_initiated_bonus_increases_acceptance_capped_at_100() {
        for opener in [FlirtApproach::Smooth, FlirtApproach::Bold] {
            let base = acceptance_chance_pct(FlirtDifficulty::Normal, true, opener);
            assert_eq!(effective_acceptance_chance_pct(FlirtDifficulty::Normal, true, opener, false), base);
            assert_eq!(effective_acceptance_chance_pct(FlirtDifficulty::Normal, true, opener, true), base + 15);
            assert_eq!(
                effective_acceptance_chance_pct(FlirtDifficulty::Normal, false, opener, true),
                acceptance_chance_pct(FlirtDifficulty::Normal, false, opener)
            );
        }
        assert_eq!(
            effective_acceptance_chance_pct(FlirtDifficulty::AlwaysYes, true, FlirtApproach::Bold, true),
            100
        );
        assert_eq!(
            effective_acceptance_chance_pct(FlirtDifficulty::Normal, true, FlirtApproach::WalkAway, true),
            0
        );
    }

    #[test]
    fn cooldown_blocks_immediate_retry_and_expires() {
        let mut cd = CooldownList::new();
        assert!(!cd.is_cooled_down(0x1111, 1000));
        cd.record(0x1111, 1000);
        assert!(cd.is_cooled_down(0x1111, 1000 + REJECT_COOLDOWN_MS - 1));
        assert!(!cd.is_cooled_down(0x1111, 1000 + REJECT_COOLDOWN_MS + 1));
    }

    #[test]
    fn chat_is_won_by_fitting_replies() {
        use FlirtApproach::{Bold, Smooth};
        for pair in PAIRS {
            let play = |diff, opener, right: &[bool]| {
                let mut c = Chat::new(diff, opener, pair);
                let mut last = ChatResult::Continue;
                for (i, &r) in right.iter().enumerate() {
                    assert_eq!(last, ChatResult::Continue);
                    assert!(c.next_round(i as u32 * 7));
                    let pick = if c.right_is_accept == r { Smooth } else { Bold };
                    let (was_right, res) = c.answer(pick);
                    assert_eq!(was_right, r);
                    last = res;
                }
                last
            };
            let n = FlirtDifficulty::Normal;
            assert_eq!(play(n, Smooth, &[true, true]), ChatResult::Won);
            assert_eq!(play(n, Smooth, &[false, false]), ChatResult::Lost);
            assert_eq!(play(n, Smooth, &[false, true, true, true]), ChatResult::Won);
            assert_eq!(play(n, Bold, &[true, true, true]), ChatResult::Won);
            assert_eq!(play(n, Bold, &[false]), ChatResult::Lost);
            assert_eq!(play(FlirtDifficulty::Hard, Smooth, &[false]), ChatResult::Lost);
        }
    }

    #[test]
    fn chat_lines_never_repeat_and_buttons_vary() {
        for pair in PAIRS {
            let mut c = Chat::new(FlirtDifficulty::Normal, FlirtApproach::Smooth, pair);
            let mut seen = std::collections::HashSet::new();
            let mut sides = std::collections::HashSet::new();
            for i in 0..pair.lines().chat.len() as u32 {
                assert!(c.next_round(i * 13 % 100));
                assert!(seen.insert(c.line));
                sides.insert(c.right_is_accept);
            }
            assert_eq!(sides.len(), 2);
            assert!(!c.next_round(5));
        }
    }

    #[test]
    fn the_target_turns_to_the_player_and_then_stands() {
        let me = Vec3::new(10.0, 10.0, 0.0);
        let north = Vec3::new(10.0, 12.0, 0.0);
        assert!(degrees_off(0.0, me, north) < 0.1);
        assert!((degrees_off(std::f32::consts::PI, me, north) - 180.0).abs() < 0.1);
        // A quarter turn to the left looks west.
        assert!(degrees_off(std::f32::consts::FRAC_PI_2, me, Vec3::new(8.0, 10.0, 0.0)) < 0.1);

        use Stance::*;
        assert_eq!(next_stance(Loose, 170.0, false, 0, 0), Some(Turning));
        assert_eq!(next_stance(Turning, 120.0, true, 1_500, 1), None, "a turn under way is not cut off");
        assert_eq!(next_stance(Turning, 120.0, false, 300, 1), None);
        assert_eq!(next_stance(Turning, 120.0, false, 400, 1), Some(Turning));
        assert_eq!(next_stance(Turning, 10.0, true, 900, 1), Some(Standing));
        assert_eq!(next_stance(Standing, 30.0, false, 1_000, 0), None);
        assert_eq!(next_stance(Standing, 30.0, false, STAND_REFRESH_MS, 0), Some(Standing));
        assert_eq!(next_stance(Standing, 90.0, false, 100, 0), Some(Turning));
        // Whoever will not turn stands all the same, and is left in peace.
        assert_eq!(next_stance(Turning, 179.0, false, 400, TURNS), Some(Standing));
        assert_eq!(next_stance(Loose, 179.0, false, 0, TURNS), Some(Standing));
        assert_eq!(next_stance(Standing, 179.0, false, 100, TURNS), None);

        let (to, yaw) = step_to_player(me, Vec3::new(10.0, 12.5, 0.0)).unwrap();
        assert!((to.y - 11.0).abs() < 0.01 && degrees_off(yaw, me, to) < 0.1);
        let (to, yaw) = step_to_player(me, Vec3::new(8.8, 10.0, 0.0)).unwrap();
        assert!((to.x - 9.7).abs() < 0.01 && degrees_off(yaw, me, to) < 0.1);
        assert!(STAND_REFRESH_MS < STAND_TASK_MS as u64);
    }

    #[test]
    fn who_is_too_close_makes_room_and_looks_at_the_player() {
        let player = Vec3::new(4.0, -2.0, 1.0);
        for dist in [0.0_f32, 0.3, 0.6, 0.94, 1.3, 1.5] {
            for turned in 0..12 {
                let (at, yaw) = (turned as f32 * 0.5, turned as f32 * 0.7);
                let here = Vec3::new(player.x + at.cos() * dist, player.y + at.sin() * dist, 1.0);
                let all = places_with_room(here, yaw, player);
                assert!(!all.is_empty(), "{dist}");
                for (to, looks) in all {
                    assert!((to.dist_2d(player) - ROOM_M).abs() < 0.01);
                    assert!(degrees_off(looks, to, player) < 0.5);
                    assert!(here.dist_2d(to) < TURN_DRIFT_M, "{dist}: only a step");
                }
            }
        }
        // Back to the player: straight on. Face to the player: aside rather than about.
        let here = Vec3::new(4.0, -1.4, 1.0);
        assert!((places_with_room(here, 0.0, player)[0].0.x - 4.0).abs() < 0.01);
        assert!((places_with_room(here, std::f32::consts::PI, player)[0].0.x - 4.0).abs() > 0.5);
    }

    #[test]
    fn next_chat_round_does_not_turn_a_target_who_walked_away() {
        // Seven metres is beyond the distance at which the talk ends.
        const POS: usize = crate::rva::ENT_POS_OFF / 4;
        let player = [0u32; POS + 4];
        let mut target = [0u32; POS + 4];
        target[POS..].copy_from_slice(&crate::math::pack_world_pos(Vec3::new(7.0, 0.0, 0.0)));
        let mut st = FlirtState::new();
        st.target_ped = target.as_ptr() as usize;
        // Both buffers contain the position field. The range check must stop before any native call.
        unsafe { face_player_locked(&mut st, player.as_ptr() as usize, 4_000) };
        assert_eq!(st.last_face_ms, 0);
    }

    #[test]
    fn focus_range_is_independent_of_camera_and_player_heading() {
        let p = Vec3::new(0.0, 0.0, 5.0);
        for (x, y) in [(0., 2.), (0., -2.), (2., 0.), (-2., 0.)] {
            assert!(in_flirt_range(p, Vec3::new(x, y, 5.0)));
        }
        assert!(!in_flirt_range(p, Vec3::new(0., 4.5, 5.)));
        assert!(!in_flirt_range(p, Vec3::new(0., 2., 8.)));
        assert!(!in_flirt_range(p, Vec3::new(f32::NAN, 1., 5.)));
    }
}
