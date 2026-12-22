//! 실시간 전사의 판단(스레드도 시계도 없다): 소리가 여기까지 쌓였을 때 무엇을 듣고 무엇을 확정할까.
//!
//! - 말하는 구간이 이어지는 동안 그 구간을 처음부터 되풀이해 듣는다. 연속한 두 결과가 똑같이 말한 앞부분을 문장 끝까지
//!   확정하고(`lines`), 나머지는 아직 바뀔 수 있는 글(`tail`)로 보인다.
//! - 0.6초 넘게 쉬면 구간을 닫고 모두 확정한다. 15초를 넘으면 확정된 곳에서 끊고, 확정된 것이 없으면 30초에서 끊는다.
//! - 되풀이 간격은 1초와 "앞 인식에 걸린 시간의 1.5배" 가운데 큰 것. 인식이 소리보다 느리면 되풀이를 그만두고 닫힌 구간만 듣는다.
//! - 30초 넘게 밀리면(모델이 늦게 왔거나 아주 느린 컴퓨터) 구간을 따지지 않고 쉬는 곳에서 끊은 긴 조각으로 따라잡는다.

use std::time::Duration;

use super::cut::{quiet_cut, quiet_near};
use super::talk::Ear;
use super::transcribe::{Tail, Track, PIECE_MAX, PIECE_MIN};
use super::words::{self, Word};
use super::{frames_to_ms, SAMPLE_RATE};
use crate::protocol::ErrorCode;
use crate::stt::Seg;

const SECOND: u64 = SAMPLE_RATE as u64;
/// 구간이 이보다 길어지면 확정된 곳에서 끊는다.
const REGION_MAX: u64 = SECOND * 15;
/// 끊을 때 확정된 곳의 앞뒤로 조용한 곳을 찾는 너비(0.6초).
const NEAR: u64 = SECOND * 6 / 10;
/// 되풀이하는 가장 짧은 간격이자, 처음 들어 볼 만한 구간의 길이.
const AGAIN: u64 = SECOND;
/// 이보다 짧은 소리는 느린지 볼 때 이만큼으로 친다(짧은 소리도 인식에 드는 밑천이 있다).
const FAIR: u64 = SECOND * 2;
/// 한 낱말짜리 구간("네.")은 이만큼 다음 말을 기다렸다가 한 줄로 묶는다(3초).
const HOLD_MS: u64 = 3_000;
/// 한 번에 듣고 크기를 재는 길이(파일에서 읽는 단위).
const READ: u64 = SECOND / 2;

/// 소리를 읽고 인식하는 손.
pub trait Booth {
    fn read(&mut self, at: u64, frames: usize, out: &mut Vec<f32>) -> Result<(), ErrorCode>;
    /// 인식 결과(실패하면 `None`)와 걸린 시간.
    fn hear(&mut self, at: u64, pcm: &[f32]) -> (Option<Vec<Seg>>, Duration);
}

pub struct Live {
    ear: Ear,
    /// 앞 결과에서 아직 확정하지 않은 낱말들.
    prev: Vec<Word>,
    /// 지금 구간에서 이미 확정한 글자와 그 끝(ms).
    said: String,
    said_ms: u64,
    /// 다음 말을 기다리는 한 낱말짜리 구간.
    held: Vec<Word>,
    /// 소리가 여기까지 쌓이면 다시 듣는다.
    again: u64,
    slow: bool,
    buf: Vec<f32>,
}

impl Live {
    pub fn new() -> Self {
        Live {
            ear: Ear::new(0),
            prev: Vec::new(),
            said: String::new(),
            said_ms: 0,
            held: Vec::new(),
            again: 0,
            slow: false,
            buf: Vec::new(),
        }
    }

    /// 여기까지 살폈다(표본).
    pub fn at(&self) -> u64 {
        self.ear.at()
    }

    /// 인식이 소리보다 느린가.
    pub fn slow(&self) -> bool {
        self.slow
    }

    /// 소리가 `end`까지 쌓였다. 많아야 한 번 인식하고 돌아온다. 할 일이 없었으면 false.
    pub fn advance(&mut self, end: u64, closed: bool, booth: &mut dyn Booth, track: &Track) -> Result<bool, ErrorCode> {
        if end - self.at() >= PIECE_MAX as u64 {
            let from = self.ear.open().map_or(self.at(), |t| t.start);
            return self.take_long(from, booth, track).map(|_| true);
        }
        // 새 소리의 크기를 살핀다. 구간이 닫히면 그것부터 듣는다.
        loop {
            let top = self.ear.open().map_or(u64::MAX, |t| t.start + PIECE_MAX as u64);
            let to = end.min(top).min(self.at() + READ);
            booth.read(self.at(), to.saturating_sub(self.at()) as usize, &mut self.buf)?;
            let (used, talk) = self.ear.push(&self.buf);
            if let Some((from, to)) = talk {
                let (segs, _) = self.listen(from, to, booth)?;
                self.settle_all(segs, from, to, track);
                return Ok(true);
            }
            if used == 0 {
                break;
            }
        }
        let at = self.at();
        let Some(talk) = self.ear.open() else {
            if closed || self.held.last().is_some_and(|w| frames_to_ms(at) > w.end_ms + HOLD_MS) {
                self.let_go(track);
            }
            track.text().upto_ms = frames_to_ms(at);
            return Ok(false);
        };
        if closed {
            let (segs, _) = self.listen(talk.start, at, booth)?;
            self.settle_all(segs, talk.start, at, track);
            self.let_go(track);
            self.ear.jump(at);
            return Ok(true);
        }
        if at + SECOND / 10 >= talk.start + PIECE_MAX as u64 {
            return self.take_long(talk.start, booth, track).map(|_| true);
        }
        if self.slow || at < self.again.max(talk.start + AGAIN) {
            return Ok(false);
        }
        let (segs, took) = self.listen(talk.start, at, booth)?;
        self.again = at + AGAIN.max(took.as_millis() as u64 * SECOND / 1000 * 3 / 2);
        if let Some(segs) = segs {
            self.compare(&segs, talk.start, at, booth, track)?;
        }
        Ok(true)
    }

    /// `from`부터 긴 조각 하나를 쉬는 곳에서 끊어 듣고 모두 확정한다.
    fn take_long(&mut self, from: u64, booth: &mut dyn Booth, track: &Track) -> Result<(), ErrorCode> {
        booth.read(from, PIECE_MAX, &mut self.buf)?;
        let to = from + quiet_cut(&self.buf, PIECE_MIN) as u64;
        let (segs, _) = self.listen(from, to, booth)?;
        self.settle_all(segs, from, to, track);
        self.ear.jump(to);
        Ok(())
    }

    fn listen(&mut self, from: u64, to: u64, booth: &mut dyn Booth) -> Result<(Option<Vec<Seg>>, Duration), ErrorCode> {
        booth.read(from, (to - from) as usize, &mut self.buf)?;
        let (segs, took) = booth.hear(from, &self.buf);
        let sound = Duration::from_millis(frames_to_ms((to - from).max(FAIR)));
        // 한 번 느렸으면 넉넉히 빨라질 때까지 느린 것으로 본다(왔다 갔다 하지 않게).
        self.slow = took > if self.slow { sound / 2 } else { sound };
        Ok((segs, took))
    }

    /// 되풀이해 들은 결과를 앞 결과와 견줘 같은 앞부분을 확정하고, 구간이 길어졌으면 확정된 곳에서 끊는다.
    fn compare(&mut self, segs: &[Seg], from: u64, to: u64, booth: &mut dyn Booth, track: &Track) -> Result<(), ErrorCode> {
        let mut rest = words::words(segs, frames_to_ms(from), frames_to_ms(to));
        rest.drain(..words::said_count(&self.said, &rest));
        let long = to - from >= REGION_MAX;
        let mut sure = words::settled(&self.prev, &rest);
        if sure == 0 && long && self.said.is_empty() {
            // 문장이 끝나지 않고 길어진다: 두 결과가 같은 데까지만이라도.
            sure = words::agreed(&self.prev, &rest);
        }
        let now: Vec<Word> = rest.drain(..sure).collect();
        if let Some(last) = now.last() {
            self.said += &words::keys(&now);
            self.said_ms = last.end_ms;
            let mut line = std::mem::take(&mut self.held);
            line.extend(now);
            track.text().lines.extend(words::lines(&line));
        }
        self.prev = rest;
        self.show(track, to);
        if long && !self.said.is_empty() {
            // 확정된 끝 가까이 조용한 곳에서 끊어 새 구간을 연다.
            let mid = (self.said_ms * SECOND / 1000).clamp(from, to);
            let near = mid.saturating_sub(NEAR).max(from);
            booth.read(near, (mid + NEAR).min(to).saturating_sub(near) as usize, &mut self.buf)?;
            self.ear.jump(near + quiet_near(&self.buf, (mid - near) as usize) as u64);
            self.said.clear();
        }
        Ok(())
    }

    /// 구간의 마지막 결과로 남은 글을 모두 확정한다. 인식이 실패했으면 앞 결과로 한다.
    fn settle_all(&mut self, segs: Option<Vec<Seg>>, from: u64, to: u64, track: &Track) {
        let prev = std::mem::take(&mut self.prev);
        let rest = match segs {
            Some(segs) => {
                let mut all = words::words(&segs, frames_to_ms(from), frames_to_ms(to));
                all.drain(..words::said_count(&self.said, &all));
                all
            }
            None => prev,
        };
        self.said.clear();
        // 새 구간은 처음부터 다시 잰다.
        self.again = 0;
        self.held.extend(rest);
        if self.held.len() > 1 {
            self.let_go(track);
        }
        self.show(track, to);
    }

    /// 다음 말을 기다리던 글을 줄로 내보낸다.
    fn let_go(&mut self, track: &Track) {
        let mut text = track.text();
        text.lines.extend(words::lines(&self.held));
        text.tail = None;
        self.held.clear();
    }

    /// 아직 확정하지 않은 글과 어디까지 들었는지를 보인다.
    fn show(&self, track: &Track, to: u64) {
        let open: Vec<Word> = self.held.iter().chain(&self.prev).cloned().collect();
        let mut text = track.text();
        text.tail = open.first().map(|w| Tail { start_ms: w.start_ms, text: words::text(&open) });
        text.upto_ms = frames_to_ms(to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 대본: (처음 ms, 끝 ms, 낱말). 소리와 인식 결과를 함께 지어낸다.
    struct Stage {
        script: Vec<(u64, u64, String)>,
        pcm: Vec<f32>,
        /// 들은 소리의 길이(ms)로 정하는 인식 시간(ms).
        cost: fn(u64) -> u64,
        /// 이 번째 인식은 실패한다.
        fails: fn(usize) -> bool,
        /// (처음 ms, 끝 ms, 인식한 때의 소리 끝 ms).
        heard: Vec<(u64, u64, u64)>,
        now: u64,
    }

    impl Stage {
        /// 문장들(`(글, 뒤에 쉬는 ms)`). 낱말마다 글자당 120ms.
        fn new(text: &[(&str, u64)]) -> Self {
            let (mut script, mut at) = (Vec::new(), 500);
            for (line, rest) in text {
                for w in line.split(' ') {
                    let end = at + 120 * w.chars().filter(|c| c.is_alphanumeric()).count() as u64;
                    script.push((at, end, w.to_string()));
                    at = end + 40;
                }
                at += rest;
            }
            let mut pcm = vec![0.0005f32; (at + 500) as usize * 16];
            for (from, to, _) in &script {
                for (i, x) in pcm[*from as usize * 16..*to as usize * 16].iter_mut().enumerate() {
                    *x = (i as f32 * 0.17).cos() * 0.2;
                }
            }
            Stage { script, pcm, cost: |_| 300, fails: |_| false, heard: Vec::new(), now: 0 }
        }

        fn said(&self) -> String {
            self.script.iter().map(|w| w.2.as_str()).collect::<Vec<_>>().join(" ")
        }

        /// 실제 시간처럼 소리를 조금씩 주며 끝까지 듣는다. 단계마다 `look`(지금 ms, 글)을 부른다.
        fn play(&mut self, mut look: impl FnMut(u64, &Track)) -> Vec<RecLine> {
            let (mut live, track, total) = (Live::new(), Track::default(), self.pcm.len() as u64);
            let mut seen: Vec<RecLine> = Vec::new();
            loop {
                self.now = (self.now + 200).min(total / 16);
                let closed = self.now == total / 16;
                let end = if closed { total } else { self.now * 16 };
                let busy = live.advance(end, closed, self, &track).unwrap();
                {
                    let text = track.text();
                    assert_eq!(text.lines[..seen.len()], seen[..], "확정한 줄은 바뀌지 않는다");
                    seen = text.lines.clone();
                    assert!(text.upto_ms <= self.now);
                }
                look(self.now, &track);
                if closed && !busy {
                    assert!(track.text().tail.is_none());
                    return seen;
                }
            }
        }
    }

    use crate::rec::RecLine;

    impl Booth for Stage {
        fn read(&mut self, at: u64, frames: usize, out: &mut Vec<f32>) -> Result<(), ErrorCode> {
            out.clear();
            out.extend_from_slice(&self.pcm[at as usize..(at as usize + frames).min(self.pcm.len())]);
            Ok(())
        }

        /// 조각 안의 낱말을 말한다. 끝이 잘린 낱말은 엉뚱하게 듣고, 문장마다 글 조각 하나다.
        fn hear(&mut self, at: u64, pcm: &[f32]) -> (Option<Vec<Seg>>, Duration) {
            let (from, to) = (at / 16, at / 16 + pcm.len() as u64 / 16);
            self.heard.push((from, to, self.now));
            let took = (self.cost)(to - from);
            self.now += took;
            let mut segs: Vec<Seg> = Vec::new();
            for (a, b, w) in self.script.iter().filter(|(a, b, _)| (a + b) / 2 >= from && a + 60 < to) {
                let whole = *b <= to + 60;
                let text = if whole { w.as_str() } else { "어" };
                let (start_ms, end_ms) = (a.saturating_sub(from), b.min(&to) - from);
                match segs.last_mut().filter(|s| !s.text.ends_with('.')) {
                    Some(s) => {
                        s.end_ms = end_ms;
                        s.text += " ";
                        s.text += text;
                    }
                    None => segs.push(Seg { start_ms, end_ms, text: text.into() }),
                }
            }
            let ok = !(self.fails)(self.heard.len());
            (ok.then_some(segs), Duration::from_millis(took))
        }
    }

    fn joined(lines: &[RecLine]) -> String {
        lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    const TALK: &[(&str, u64)] = &[
        ("오늘 회의를 시작하겠습니다.", 200),
        ("지난주에 이야기한 급식실 공사 일정부터 보겠습니다.", 900),
        ("공사는 다음 달 둘째 주로 미루기로 했습니다.", 300),
        ("그 사이 임시 급식실을 쓰는데", 700),
        ("자리가 모자라면 두 번에 나눠 먹습니다.", 100),
        ("다른 의견 있으신가요?", 1500),
        ("없으면 다음 안건으로 넘어가겠습니다.", 100),
    ];

    #[test]
    fn words_grow_in_the_tail_and_settle_once() {
        let mut s = Stage::new(TALK);
        let mut tails = 0;
        let mut first = None;
        let lines = s.play(|now, track| {
            let text = track.text();
            tails += usize::from(text.tail.is_some());
            if !text.lines.is_empty() {
                first.get_or_insert(now);
            }
        });
        assert_eq!(joined(&lines), s.said(), "빠진 낱말도 두 번 나온 낱말도 없다");
        assert!(tails > 10, "말하는 동안 확정 전 글이 보인다: {tails}");
        assert!(first.unwrap() < 5_000, "첫 문장은 쉬지 않아도 확정된다: {first:?}");
        assert!(lines.iter().all(|l| l.text.contains(' ')), "한 낱말짜리 줄이 없다: {:?}", lines.len());
        assert!(lines.len() >= 6, "{}", lines.len());
        assert!(lines.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
    }

    #[test]
    fn long_talk_is_cut_where_it_is_settled() {
        let sentence = "이번 사업은 세 단계로 나누어 진행하고 단계마다 결과를 확인합니다.";
        let mut s = Stage::new(&[(sentence, 120); 14]);
        let lines = s.play(|_, _| {});
        assert_eq!(joined(&lines), s.said());
        assert_eq!(lines.len(), 14);
        let longest = s.heard.iter().map(|h| h.1 - h.0).max().unwrap();
        assert!(longest < 18_000, "15초를 넘으면 끊는다: {longest}");
        // 마침표가 나오지 않아도 30초를 넘기지 않고 낱말은 거의 다 남는다.
        let talk: Vec<String> = (0..30).map(|i| format!("그리고 {i}번째로 계속 이어지는 말인데")).collect();
        let mut s = Stage::new(&talk.iter().map(|t| (t.as_str(), 40)).collect::<Vec<_>>());
        let lines = s.play(|_, _| {});
        assert!(s.heard.iter().all(|h| h.1 - h.0 <= 30_000));
        let (got, want) = (joined(&lines).split(' ').count(), s.script.len());
        assert!(got.abs_diff(want) <= 4, "{got} / {want}");
    }

    #[test]
    fn repeats_wait_for_the_machine() {
        let sentence = "이번 사업은 세 단계로 나누어 진행하고 단계마다 결과를 확인합니다.";
        // 인식 한 번에 1.6초: 되풀이는 적어도 2.4초마다.
        let mut s = Stage::new(&[(sentence, 120); 4]);
        s.cost = |_| 1_600;
        let lines = s.play(|_, _| {});
        assert_eq!(joined(&lines), s.said());
        let same: Vec<_> = s.heard.windows(2).filter(|w| w[0].0 == w[1].0).collect();
        assert!(!same.is_empty() && same.iter().all(|w| w[1].1 - w[0].1 >= 2_400), "{:?}", s.heard);
        // 인식이 소리보다 느리면 닫힌 구간만 한 번씩 듣는다.
        let mut s = Stage::new(&[(sentence, 900); 6]);
        s.cost = |ms| ms * 5 / 4 + 2_000;
        let lines = s.play(|_, _| {});
        assert_eq!(joined(&lines), s.said());
        let again = s.heard.windows(2).filter(|w| w[0].0 == w[1].0).count();
        assert!(again <= 1, "처음 한 번 재 본 뒤로는 되풀이하지 않는다: {:?}", s.heard);
    }

    #[test]
    fn a_lone_word_waits_for_company() {
        let mut s = Stage::new(&[("네.", 1_000), ("그렇게 하겠습니다.", 1_000), ("네.", 9_000), ("다음 안건입니다.", 800)]);
        let lines = s.play(|_, _| {});
        let texts: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["네. 그렇게 하겠습니다.", "네.", "다음 안건입니다."]);
    }

    #[test]
    fn failed_hearing_keeps_what_was_heard() {
        let mut s = Stage::new(&[("오늘 회의를 시작하겠습니다.", 1_500)]);
        // 셋째 뒤로는 모두 실패: 앞에서 들은 글이라도 남는다.
        s.fails = |n| n > 2;
        let lines = s.play(|_, _| {});
        assert_eq!(lines.len(), 1);
        assert!(lines[0].text.starts_with("오늘"), "{} 글자", lines[0].text.chars().count());
    }

    #[test]
    fn far_behind_is_caught_up_in_long_pieces() {
        let sentence = "이번 사업은 세 단계로 나누어 진행하고 단계마다 결과를 확인합니다.";
        let mut s = Stage::new(&[(sentence, 700); 20]);
        s.now = 90_000;
        let lines = s.play(|_, _| {});
        assert_eq!(joined(&lines), s.said());
        assert!(s.heard[0].0 == 0 && s.heard[0].1 >= 15_000 && s.heard[0].1 <= 30_000, "{:?}", s.heard[0]);
    }
}
