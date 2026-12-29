//! Compare the two ends of a visible frame. A freeze, redraw or unmute never repeats an old cue.

use super::{Art, Banner, Blow, Burst, FINISH, Fight, KICK, Phase, Prop, RAY, STAR, Thumb, side_of};
use crate::sound::effects::Sample;

type Clip = &'static [u8];

macro_rules! clip {
    ($name:expr) => {
        include_bytes!(concat!("../../../assets/arena/audio/", $name, ".pcm")) as Clip
    };
}

macro_rules! voice {
    ($side:expr, $line:literal) => {
        [clip!(concat!("blue-", $line)), clip!(concat!("red-", $line))][$side]
    };
}

pub fn ambience() -> Sample {
    Sample::new(clip!("murmur"), 0.0, 0.55, 1.0).looping()
}

pub fn click(prop: Prop, x: f32, wet: bool) -> Sample {
    let (pcm, gain, pitch) = match prop {
        Prop::Fighter(side) => (voice!(side, "attack"), 0.65, 1.0),
        Prop::Beast(_) if wet => (clip!("splash"), 0.55, 1.1),
        Prop::Beast(_) => (clip!("roar"), 0.5, 1.1),
        Prop::Judge => (clip!("gong"), 0.55, 1.25),
        Prop::Versus => (clip!("block"), 0.65, 1.0),
        Prop::Disc(side) => (clip!("blip"), 0.6, 1.2 + side as f32 * 0.2),
        Prop::Crowd => (clip!("cheer"), 0.5, 1.0),
        Prop::Lamp => (clip!("tick"), 0.8, 0.85),
        Prop::Sky => (clip!("star"), 0.6, 1.0),
        Prop::Floor => (clip!("tick"), 0.7, 1.2),
        Prop::Duck(_) => (clip!("blip"), 0.55, 1.75),
    };
    Sample::new(pcm, x / 320.0, gain, pitch)
}

pub fn reactions(fight: &Fight, mut emit: impl FnMut(Sample)) {
    if let Some(x) = fight.antics.squeak {
        emit(Sample::new(clip!("blip"), x / 320.0, 0.45, 2.0));
    }
    if let Some(side) = fight.antics.splat {
        emit(Sample::new(clip!("hit"), side_of(side) * 0.4, 0.55, 1.3));
    }
}

pub struct Frame {
    banner: Option<Banner>,
    thumb: Thumb,
    airborne: [bool; 2],
    move_time: Option<f32>,
    landed: usize,
    since: f32,
    finish_landed: usize,
}

impl Frame {
    pub fn capture(fight: &Fight) -> Self {
        Self {
            banner: fight.banner().map(|(banner, _)| banner),
            thumb: fight.thumb(),
            airborne: fight.fighters.each_ref().map(|f| f.lift > 0.0),
            move_time: fight.act.as_ref().map(|act| act.t),
            landed: fight.act.as_ref().map_or(0, |act| act.landed),
            since: fight.since,
            finish_landed: fight.finish_landed,
        }
    }

    pub fn play(self, fight: &Fight, wet: bool, mut emit: impl FnMut(Sample)) {
        let mut play = |clip, pan, gain, pitch| emit(Sample::new(clip, pan, gain, pitch));
        let banner = fight.banner().map(|(banner, _)| banner);
        if banner != self.banner
            && let Some(banner) = banner
        {
            let call = match banner {
                Banner::Versus => clip!("ready"),
                Banner::Fight => clip!("fight"),
                Banner::Finish => clip!("finish"),
                Banner::Pit => {
                    if wet {
                        clip!("splash")
                    } else {
                        clip!("roar")
                    }
                }
                Banner::Victory => clip!("victory"),
                Banner::Spared => clip!("spared"),
                Banner::NoContest => clip!("no-contest"),
            };
            play(call, 0.0, 0.9, 1.0);
            match banner {
                Banner::Spared | Banner::Victory => play(clip!("cheer"), 0.0, 1.0, 1.0),
                Banner::NoContest => play(clip!("boo"), 0.0, 0.9, 1.0),
                Banner::Pit => play(clip!("land"), 0.0, 0.7, 0.75),
                _ => {}
            }
        }
        match fight.phase {
            Phase::Entering => {
                for (side, fighter) in fight.fighters.iter().enumerate() {
                    if self.airborne[side] && fighter.lift == 0.0 {
                        play(clip!("land"), side_of(side) * 0.55, 0.8, if side == 0 { 1.05 } else { 0.9 });
                    }
                }
            }
            Phase::Judgement(_) if self.thumb == Thumb::Sideways && self.thumb != fight.thumb() => {
                play(clip!("gong"), 0.0, 0.9, 1.0);
                if fight.thumb() == Thumb::Down {
                    play(clip!("boo"), 0.0, 0.9, 1.0);
                }
            }
            Phase::Fighting => self.spar(fight, &mut play),
            // Still mode jumps straight to the result banner, skipping the blows.
            Phase::Finale(winner) if !fight.is_over() => {
                let pan = side_of(winner) * 0.35;
                if self.since < 1.15 && fight.since >= 1.15 {
                    play(voice!(winner, "last"), pan, 0.95, 1.0);
                    play(clip!("charge"), pan, 0.75, 1.0);
                }
                for i in self.finish_landed..fight.finish_landed {
                    let blow = FINISH.blows[i];
                    impact(blow, -pan, i, 1.0, &mut play);
                    if blow.at == KICK {
                        play(clip!("boom"), 0.0, 0.72, 1.0);
                        play(clip!("gasp"), 0.0, 1.0, 1.0);
                    }
                }
                if self.since < STAR.0 && fight.since >= STAR.0 {
                    play(clip!("star"), -pan, 0.9, 1.0);
                }
            }
            _ => {}
        }
    }

    fn spar(&self, fight: &Fight, play: &mut impl FnMut(Clip, f32, f32, f32)) {
        let Some(act) = &fight.act else { return };
        let side = act.who;
        let pan = side_of(side) * 0.35;
        if self.move_time.is_none() {
            let sound = match act.art {
                Art::Skyfall => voice!(side, "thunder"),
                Art::Uppercut => voice!(side, "inferno"),
                Art::Flurry => voice!(side, "flurry"),
                Art::Beam => voice!(side, "cannon"),
                Art::Rave => voice!(side, "cyclone"),
                Art::Sever => voice!(side, "splitter"),
                Art::Stumble => voice!(side, "hurt"),
                Art::Heal => clip!("star"),
                Art::Charge | Art::Struggle => clip!("charge"),
                Art::Cut | Art::Combo | Art::Blitz | Art::Clash => clip!("dash"),
            };
            let source = if act.art.is_mutual() { 0.0 } else { pan };
            play(sound, source, 0.9, 1.0);
            match act.art {
                Art::Combo if fight.seed.is_multiple_of(3) => play(voice!(side, "attack"), pan, 0.9, 1.0),
                Art::Charge if !fight.deliberating => play(voice!(side, "charge"), pan, 0.85, 1.0),
                _ => {}
            }
        }
        if matches!(act.art, Art::Struggle | Art::Beam)
            && self.move_time.is_some_and(|old| old < RAY.0 && act.t >= RAY.0)
        {
            play(clip!("beam"), 0.0, 0.7, 1.0);
        }
        for hit in self.landed..act.landed {
            let blow = act.art.moves().blows[hit];
            let target = match act.art {
                Art::Blitz if !blow.heavy => fight.streaks.last().map_or(0.0, |s| s.to.0 / 200.0),
                Art::Struggle => fight.meeting() / 140.0,
                Art::Clash | Art::Blitz => 0.0,
                _ => -pan,
            };
            let pitches = [1.0, 1.13, 0.94, 1.06];
            let pitch = pitches[(hit + (fight.seed & 3) as usize) % pitches.len()];
            if act.art == Art::Clash || (act.blocked && !act.art.is_technique()) {
                play(clip!("block"), target, if blow.heavy { 0.9 } else { 0.62 }, pitch);
            } else if !blow.heavy && matches!(act.art, Art::Struggle | Art::Beam) {
                play(clip!("pulse"), target, 0.43, 1.45 * pitch);
            } else if act.art == Art::Blitz && !blow.heavy {
                play(clip!("jab"), target, 0.52, 1.35 * pitch);
            } else {
                impact(blow, target, hit, pitch, play);
                if blow.heavy && (act.art.is_technique() || act.art.is_mutual()) {
                    play(clip!("applause"), 0.0, 0.9, pitch);
                } else if act.art == Art::Combo && blow.heavy && fight.seed.is_multiple_of(4) {
                    play(voice!(1 - side, "hurt"), target, 0.85, 1.0);
                }
            }
        }
    }
}

fn impact(blow: Blow, pan: f32, hit: usize, pitch: f32, play: &mut impl FnMut(Clip, f32, f32, f32)) {
    let clip = match blow.burst {
        Burst::Bolt => clip!("bolt"),
        Burst::Fire => clip!("fire"),
        Burst::Dust => clip!("boom"),
        Burst::Slash => clip!("slash"),
        Burst::Spark if blow.heavy => clip!("heavy"),
        Burst::Spark => [clip!("hit"), clip!("jab"), clip!("strike")][hit % 3],
    };
    play(clip, pan, 0.8, pitch);
    if blow.burst == Burst::Slash || blow.burst == Burst::Bolt {
        let body = if blow.heavy { clip!("heavy") } else { clip!("strike") };
        play(body, pan, 0.65, pitch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::fight::{Activity, Bout, Corner, Ruling};

    #[test]
    fn lobby_reactions_play_once_on_impact() {
        let mut fight = Fight::lobby();
        for prop in [Prop::Floor, Prop::Crowd] {
            assert!(fight.click(prop, 120.0, 0.0, crate::arena::Theme::Gladiators).is_some());
        }
        let mut clips = Vec::new();
        for _ in 0..120 {
            fight.clown(1.0 / 30.0);
            reactions(&fight, |sample| clips.push(sample.pcm));
        }
        assert_eq!(clips.len(), 2);
        assert!(clips.contains(&clip!("hit")) && clips.contains(&clip!("blip")));
    }

    fn watch(fight: &mut Fight, ruling: Ruling, wet: bool) -> Vec<Clip> {
        let bout = Bout { corners: [Corner::Fighting; 2], ruling };
        let mut activity = [Activity::default(), Activity::default()];
        let mut clips = Vec::new();
        for _ in 0..600 {
            let before = Frame::capture(fight);
            fight.advance(1.0 / 30.0, bout, activity.each_mut());
            before.play(fight, wet, |sample| clips.push(sample.pcm));
        }
        clips
    }

    #[test]
    fn the_crowd_reacts_once_per_decision_and_replay_skips_the_judge() {
        let mut fight = Fight::new(5);
        let clips = watch(&mut fight, Ruling::Winner(1), false);
        for cue in [
            clip!("ready"),
            clip!("fight"),
            clip!("gong"),
            clip!("boo"),
            clip!("finish"),
            clip!("red-last"),
            clip!("gasp"),
            clip!("roar"),
            clip!("victory"),
            clip!("cheer"),
        ] {
            assert_eq!(clips.iter().filter(|&&clip| clip == cue).count(), 1);
        }
        fight.replay();
        let replay = watch(&mut fight, Ruling::Winner(1), true);
        assert!(replay.starts_with(&[clip!("finish"), clip!("red-last")]));
        assert!(replay.contains(&clip!("splash")) && !replay.contains(&clip!("roar")));
        assert!(replay.ends_with(&[clip!("victory"), clip!("cheer")]));
        assert!(!replay.contains(&clip!("boo")));
    }

    #[test]
    fn a_tie_gets_cheers_and_no_contest_gets_boos() {
        let tie = watch(&mut Fight::new(3), Ruling::Tie, false);
        assert!(tie.ends_with(&[clip!("spared"), clip!("cheer")]));
        assert!(!tie.contains(&clip!("boo")));
        let cancelled = watch(&mut Fight::new(3), Ruling::NoContest, false);
        assert!(cancelled.ends_with(&[clip!("no-contest"), clip!("boo")]));
        assert!(!cancelled.contains(&clip!("cheer")));
    }

    #[test]
    fn a_static_result_does_not_play_skipped_blows() {
        let mut fight = Fight::new(3);
        let before = Frame::capture(&fight);
        fight.still(Bout { corners: [Corner::Done; 2], ruling: Ruling::Winner(0) });
        let mut clips = Vec::new();
        before.play(&fight, false, |sample| clips.push(sample.pcm));
        assert!(clips == [clip!("victory"), clip!("cheer")]);
        Frame::capture(&fight).play(&fight, false, |_| panic!("repeated the result"));
    }

    #[test]
    fn each_fighter_calls_their_own_techniques_and_blocks_sound_once() {
        let mut fight = Fight::new(3);
        fight.go_to(Phase::Fighting);
        for (art, _) in Art::TECHNIQUES {
            let calls = [0, 1].map(|side| {
                fight.act = None;
                let before = Frame::capture(&fight);
                fight.begin(art, side, false);
                let mut clips = Vec::new();
                before.play(&fight, false, |sample| clips.push(sample.pcm));
                assert_eq!(clips.len(), 1);
                clips[0]
            });
            assert!(calls[0] != calls[1]);
        }
        fight.begin(Art::Cut, 0, true);
        let before = Frame::capture(&fight);
        fight.act.as_mut().unwrap().t = 0.32;
        fight.play();
        let mut hit = Vec::new();
        before.play(&fight, false, |sample| hit.push(sample.pcm));
        assert!(hit == [clip!("block")]);
        Frame::capture(&fight).play(&fight, false, |_| panic!("repeated a frozen hit"));
    }
}
