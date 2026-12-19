use crate::error::Result;

/// Turns text into vectors whose dot product grows with likeness in
/// meaning. Every vector has length one.
pub trait Embedder {
    /// Names the model. Vectors made under another name never match.
    fn model(&self) -> &str;

    /// The least likeness that counts as a match, once what texts of one
    /// language share is left out.
    fn threshold(&self) -> f32;

    fn passages(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;

    fn query(&mut self, text: &str) -> Result<Vec<f32>>;
}

pub(crate) fn likeness(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The direction the vectors share, or None when they cancel out.
pub(crate) fn center(vectors: &[Vec<f32>]) -> Option<Vec<f32>> {
    let mut sum = vec![0.0; vectors.first()?.len()];
    for vector in vectors {
        for (total, x) in sum.iter_mut().zip(vector) {
            *total += x;
        }
    }
    let norm = likeness(&sum, &sum).sqrt();
    if !norm.is_normal() {
        return None;
    }
    sum.iter_mut().for_each(|x| *x /= norm);
    Some(sum)
}

/// Ordinary sentences that stand in for the two languages while the
/// collection is too small to show what its own texts have in common.
pub(crate) const ORDINARY: [&str; 32] = [
    "The meeting starts at nine on Tuesday.",
    "She bought a blue coat at the market.",
    "The train was late because of snow.",
    "Add the eggs one at a time and stir.",
    "He has worked at the bank for ten years.",
    "The results were better than expected.",
    "Turn left after the church.",
    "Please send the form before Friday.",
    "The children played football in the park.",
    "The company opened a new office.",
    "I could not sleep last night.",
    "This method reduces the cost of production.",
    "The museum is closed on Mondays.",
    "The program reads a file and prints each line.",
    "They planted two apple trees behind the house.",
    "The doctor told him to rest for a week.",
    "会議は火曜日の九時に始まる。",
    "彼女は市場で青い上着を買った。",
    "雪のため電車が遅れた。",
    "卵を一つずつ加えて混ぜる。",
    "彼は十年間銀行で働いている。",
    "結果は予想よりもよかった。",
    "教会を過ぎたら左に曲がる。",
    "金曜日までに書類を送ってください。",
    "子どもたちは公園でサッカーをした。",
    "その会社は新しい事務所を開いた。",
    "昨夜は眠れなかった。",
    "この方法は製造の費用を減らす。",
    "博物館は月曜日に休館する。",
    "このプログラムはファイルを読み、一行ずつ表示する。",
    "家の裏にりんごの木を二本植えた。",
    "医者は彼に一週間休むように言った。",
];

pub(crate) fn is_japanese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, 'ぁ'..='ヿ' | '一'..='鿿' | 'ｦ'..='ﾟ'))
}

/// What texts of one language share whatever they are about. A model puts it
/// in every vector, where it makes unrelated texts look alike and
/// translations look different, so a comparison leaves it out.
pub(crate) struct Common {
    japanese: Vec<f32>,
    other: Vec<f32>,
}

impl Common {
    pub fn of<'a>(
        ordinary: &[Vec<f32>],
        collection: impl Iterator<Item = (bool, &'a [f32])>,
    ) -> Self {
        let mut sums: [(Vec<f32>, f32); 2] = Default::default();
        let mut add = |japanese: bool, vector: &[f32]| {
            let (sum, count) = &mut sums[usize::from(japanese)];
            sum.resize(vector.len(), 0.0);
            for (total, x) in sum.iter_mut().zip(vector) {
                *total += x;
            }
            *count += 1.0;
        };
        for (text, vector) in ORDINARY.iter().zip(ordinary) {
            add(is_japanese(text), vector);
        }
        for (japanese, vector) in collection {
            add(japanese, vector);
        }
        let [other, japanese] = sums.map(|(mut sum, count)| {
            sum.iter_mut().for_each(|x| *x /= count);
            sum
        });
        Self { japanese, other }
    }

    pub fn leave_out(&self, japanese: bool, vector: &mut [f32]) {
        let common = if japanese {
            &self.japanese
        } else {
            &self.other
        };
        for (x, shared) in vector.iter_mut().zip(common) {
            *x -= shared;
        }
        let norm = likeness(vector, vector).sqrt();
        if norm > f32::EPSILON {
            vector.iter_mut().for_each(|x| *x /= norm);
        }
    }
}

/// Merges two rankings by reciprocal rank, so that their scores need no
/// common scale. What both hold comes before what one holds at that rank,
/// and a tie goes to the first ranking.
pub(crate) fn fuse<K: Clone + PartialEq>(first: &[K], second: &[K]) -> Vec<K> {
    const DAMPING: f64 = 60.0;
    let mut scored: Vec<(f64, &K)> = Vec::new();
    for ranking in [first, second] {
        for (rank, id) in ranking.iter().enumerate() {
            let score = 1.0 / (DAMPING + 1.0 + rank as f64);
            match scored.iter_mut().find(|(_, known)| *known == id) {
                Some((total, _)) => *total += score,
                None => scored.push((score, id)),
            }
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, id)| id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn what_both_rankings_hold_comes_first_and_ties_go_to_the_first_ranking() {
        assert_eq!(
            fuse(&ids(&["a", "b", "c"]), &ids(&["x", "c"])),
            ids(&["c", "a", "x", "b"])
        );
    }

    #[test]
    fn the_center_is_a_unit_vector_between_its_parts() {
        let center = center(&[vec![1.0, 0.0], vec![0.0, 1.0]]).unwrap();
        assert!((center[0] - 0.5f32.sqrt()).abs() < 1e-6);
        assert_eq!(center[0], center[1]);
        assert_eq!(super::center(&[vec![1.0], vec![-1.0]]), None);
        assert_eq!(super::center(&[]), None);
    }
}
