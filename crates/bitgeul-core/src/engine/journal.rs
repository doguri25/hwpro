//! 편집 지도: 구역마다 "지금 최상위 문단 → 원본 최상위 문단 번호(None = 새 문단)".
//!
//! 처음 손댈 때(`touch`) 항등 지도로 만들고, 우리 명령으로만 갱신한다(나누기: 뒤 반쪽 None 끼움,
//! 합치기·여러 문단 지우기: 사라진 문단 지움, 칸 편집: 바꾸지 않음). 손대지 않은 구역은 `None`이다.
//! 저장(T7 `preserve::merge`)이 이 지도로 고치지 않은 문단을 원본 바이트로 되돌린다.

/// 구역마다 `None`(손대지 않음) 또는 지금 문단마다의 원본 번호.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditJournal {
    sections: Vec<Option<Vec<Option<u32>>>>,
}

/// 몇 구역의 지도 사본(되돌리기 묶음·실패 되돌리기에서 쓴다). 손대지 않았던 구역은 `None`으로 남는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalSnapshot {
    entries: Vec<(u32, Option<Vec<Option<u32>>>)>,
}

impl EditJournal {
    pub fn new(section_count: usize) -> Self {
        EditJournal { sections: vec![None; section_count] }
    }

    fn slot(&mut self, section: u32) -> &mut Option<Vec<Option<u32>>> {
        let s = section as usize;
        if s >= self.sections.len() {
            self.sections.resize(s + 1, None);
        }
        &mut self.sections[s]
    }

    /// 처음 손대는 구역이면 `para_count`개짜리 항등 지도를 만든다. 이미 있으면 그대로 둔다.
    pub fn touch(&mut self, section: u32, para_count: u32) {
        let slot = self.slot(section);
        if slot.is_none() {
            *slot = Some((0..para_count).map(Some).collect());
        }
    }

    /// 문단 `para`를 나눴다: `para + 1` 자리에 새 문단(None)을 끼운다.
    pub fn split(&mut self, section: u32, para: u32) {
        if let Some(map) = self.slot(section) {
            let at = (para as usize + 1).min(map.len());
            map.insert(at, None);
        }
    }

    /// 문단 `para`를 앞 문단에 합쳤다: `para` 자리를 지운다.
    pub fn join(&mut self, section: u32, para: u32) {
        if let Some(map) = self.slot(section) {
            if (para as usize) < map.len() {
                map.remove(para as usize);
            }
        }
    }

    /// `from_para`부터 `to_para`까지 걸친 지우기: `from_para + 1 ..= to_para` 자리를 지운다.
    pub fn remove(&mut self, section: u32, from_para: u32, to_para: u32) {
        if let Some(map) = self.slot(section) {
            let start = (from_para as usize + 1).min(map.len());
            let end = (to_para as usize + 1).min(map.len());
            if start < end {
                map.drain(start..end);
            }
        }
    }

    /// 구역의 지도. 손대지 않았거나 없는 구역이면 `None`.
    pub fn section(&self, s: u32) -> Option<&[Option<u32>]> {
        self.sections.get(s as usize).and_then(|m| m.as_deref())
    }

    /// 한 번이라도 손댄 구역이 있는가.
    pub fn is_touched(&self) -> bool {
        self.sections.iter().any(Option::is_some)
    }

    /// 주어진 구역들의 지도 사본.
    pub fn snapshot(&self, sections: &[u32]) -> JournalSnapshot {
        let mut entries: Vec<(u32, Option<Vec<Option<u32>>>)> = Vec::with_capacity(sections.len());
        for &s in sections {
            if entries.iter().any(|(e, _)| *e == s) {
                continue;
            }
            entries.push((s, self.sections.get(s as usize).cloned().flatten()));
        }
        JournalSnapshot { entries }
    }

    /// 사본에 든 구역들을 사본 때로 되돌린다(다른 구역은 그대로).
    pub fn restore(&mut self, s: &JournalSnapshot) {
        for (section, map) in &s.entries {
            *self.slot(*section) = map.clone();
        }
    }
}

impl JournalSnapshot {
    /// 사본에 든 구역 번호들.
    pub fn sections(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.iter().map(|(s, _)| *s)
    }
}
