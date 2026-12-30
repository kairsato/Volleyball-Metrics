//! Scores identities against sightings whose real names are known.

use std::collections::BTreeMap;

use crate::{Sighting, Who, iou};

/// A sighting someone has named by eye.
#[derive(Clone, Debug)]
pub struct Truth {
    pub t_ms: i64,
    pub name: String,
    pub bbox: [f32; 4],
}

#[derive(Debug)]
pub struct Score {
    /// Named sightings the detector also found.
    pub found: usize,
    pub of: usize,
    /// Share of found sightings under the number that best stands for that name,
    /// one number to one name. Splitting and mixing people both cost.
    pub right: f64,
    /// Share of numbered sightings that belong to their number's main name.
    pub pure: f64,
    /// Share of found sightings given no number.
    pub unnamed: f64,
    /// Names in the truth, and numbers that cover at least 2% of it.
    pub names: usize,
    pub numbers: usize,
    /// For each name, its share under its own number.
    pub by_name: Vec<(String, f64)>,
}

/// Largest total with each row and column used once (the Hungarian method).
pub fn assign(table: &[Vec<i64>]) -> Vec<Option<usize>> {
    let rows = table.len();
    let columns = table.first().map_or(0, Vec::len);
    let n = rows.max(columns);
    let cost = |r: usize, c: usize| {
        -table
            .get(r)
            .and_then(|row| row.get(c))
            .copied()
            .unwrap_or(0)
    };
    let (mut u, mut v) = (vec![0i64; n + 1], vec![0i64; n + 1]);
    let (mut owner, mut way) = (vec![0usize; n + 1], vec![0usize; n + 1]);
    for r in 1..=n {
        owner[0] = r;
        let mut column = 0;
        let mut low = vec![i64::MAX; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[column] = true;
            let row = owner[column];
            let (mut delta, mut next) = (i64::MAX, 0);
            for c in 1..=n {
                if used[c] {
                    continue;
                }
                let value = cost(row - 1, c - 1) - u[row] - v[c];
                if value < low[c] {
                    low[c] = value;
                    way[c] = column;
                }
                if low[c] < delta {
                    (delta, next) = (low[c], c);
                }
            }
            for c in 0..=n {
                if used[c] {
                    u[owner[c]] += delta;
                    v[c] -= delta;
                } else {
                    low[c] -= delta;
                }
            }
            column = next;
            if owner[column] == 0 {
                break;
            }
        }
        while column != 0 {
            let before = way[column];
            owner[column] = owner[before];
            column = before;
        }
    }
    let mut out = vec![None; rows];
    for (c, row) in owner.iter().enumerate().take(columns + 1).skip(1) {
        if let Some(r) = row.checked_sub(1).filter(|&r| r < rows) {
            out[r] = Some(c - 1);
        }
    }
    out
}

/// `sightings` must be in time order.
pub fn score(truth: &[Truth], sightings: &[Sighting], who: &[Who]) -> Score {
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for t in truth {
        let next = names.len();
        names.entry(&t.name).or_insert(next);
    }
    let mut found: Vec<(usize, u16)> = Vec::new();
    for t in truth {
        let from = sightings.partition_point(|s| s.t_ms < t.t_ms - 45);
        let best = sightings[from..]
            .iter()
            .enumerate()
            .take_while(|(_, s)| s.t_ms <= t.t_ms + 45)
            .map(|(k, s)| (iou(s.bbox, t.bbox), (s.t_ms - t.t_ms).abs(), from + k))
            .filter(|&(overlap, ..)| overlap >= 0.5)
            .max_by(|a, b| b.1.cmp(&a.1).then(a.0.total_cmp(&b.0)));
        if let Some((.., i)) = best {
            found.push((names[t.name.as_str()], who[i].person));
        }
    }
    let numbers = found.iter().map(|f| f.1 as usize).max().unwrap_or(0);
    let mut table = vec![vec![0i64; numbers]; names.len()];
    let mut unnamed = 0;
    for &(name, person) in &found {
        match person {
            0 => unnamed += 1,
            p => table[name][p as usize - 1] += 1,
        }
    }
    let chosen = assign(&table);
    let count = |name: usize| found.iter().filter(|f| f.0 == name).count().max(1);
    let matched = |name: usize| chosen[name].map_or(0, |c| table[name][c]);
    let total: i64 = (0..names.len()).map(matched).sum();
    let main: i64 = (0..numbers)
        .map(|c| table.iter().map(|row| row[c]).max().unwrap_or(0))
        .sum();
    Score {
        found: found.len(),
        of: truth.len(),
        right: total as f64 / found.len().max(1) as f64,
        pure: main as f64 / (found.len() - unnamed).max(1) as f64,
        unnamed: unnamed as f64 / found.len().max(1) as f64,
        names: names.len(),
        numbers: (0..numbers)
            .filter(|&c| table.iter().map(|row| row[c]).sum::<i64>() * 50 >= found.len() as i64)
            .count(),
        by_name: names
            .iter()
            .map(|(n, &i)| (n.to_string(), matched(i) as f64 / count(i) as f64))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_pairing_is_found() {
        // Greedy would take 9 and be left with 1; the best is 8 and 7.
        let table = vec![vec![9, 8], vec![7, 1]];
        assert_eq!(assign(&table), vec![Some(1), Some(0)]);
        assert_eq!(assign(&[vec![1, 5, 2]]), vec![Some(1)]);
        assert_eq!(assign(&[vec![3], vec![4]]), vec![None, Some(0)]);
    }
}
