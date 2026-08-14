use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::ResourceId,
};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(state: u64) -> Self {
        Self { state }
    }
    pub fn draw(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn uniform_index(&mut self, n: usize) -> AuraliaResult<usize> {
        if n == 0 {
            return Err(AuraliaError::InvalidArgument(
                "uniform range cannot be empty".into(),
            ));
        }
        let n = n as u64;
        let threshold = n.wrapping_neg() % n;
        loop {
            let r = self.draw();
            if r >= threshold {
                return Ok((r % n) as usize);
            }
        }
    }
    pub fn uniform_f64(&mut self) -> f64 {
        ((self.draw() >> 11) as f64) * (1.0 / 9_007_199_254_740_992.0)
    }
}

pub fn event_seed(runtime_seed: u64, instance_serial: u64, event: ResourceId) -> u64 {
    let mut h = Sha256::new();
    h.update(b"AURALIA_EVENT_RNG_V1");
    h.update(runtime_seed.to_le_bytes());
    h.update(instance_serial.to_le_bytes());
    h.update(event.0);
    u64::from_le_bytes(h.finalize()[..8].try_into().expect("slice length"))
}

pub fn node_seed(
    instance_initial_seed: u64,
    node_identity: [u8; 16],
    activation_serial: u64,
) -> u64 {
    let mut h = Sha256::new();
    h.update(instance_initial_seed.to_le_bytes());
    h.update(node_identity);
    h.update(activation_serial.to_le_bytes());
    u64::from_le_bytes(h.finalize()[..8].try_into().expect("slice length"))
}

#[derive(Debug, Clone)]
pub struct RandomSelector {
    rng: SplitMix64,
    history: VecDeque<u32>,
    avoid_last: usize,
    shuffle_bag: Vec<usize>,
    bag_cursor: usize,
}

impl RandomSelector {
    pub fn new(seed: u64, avoid_last: usize) -> Self {
        Self {
            rng: SplitMix64::new(seed),
            history: VecDeque::with_capacity(avoid_last),
            avoid_last,
            shuffle_bag: Vec::new(),
            bag_cursor: 0,
        }
    }
    pub fn choose_weighted(&mut self, children: &[u32], weights: &[f64]) -> AuraliaResult<usize> {
        if children.is_empty() || children.len() != weights.len() {
            return Err(AuraliaError::InvalidArgument(
                "children/weights mismatch".into(),
            ));
        }
        if weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
            return Err(AuraliaError::InvalidArgument(
                "weights must be finite and non-negative".into(),
            ));
        }
        let mut candidates: Vec<usize> = (0..children.len())
            .filter(|i| weights[*i] > 0.0 && !self.history.contains(&children[*i]))
            .collect();
        if candidates.is_empty() {
            self.history.clear();
            candidates = (0..children.len()).filter(|i| weights[*i] > 0.0).collect();
        }
        if candidates.is_empty() {
            candidates = (0..children.len()).collect();
        }
        let total: f64 = candidates.iter().map(|i| weights[*i]).sum();
        let chosen = if total == 0.0 {
            candidates[self.rng.uniform_index(candidates.len())?]
        } else {
            let target = self.rng.uniform_f64() * total;
            let mut acc = 0.0;
            let mut selected = *candidates.last().expect("not empty");
            for i in candidates {
                acc += weights[i];
                if acc > target {
                    selected = i;
                    break;
                }
            }
            selected
        };
        self.remember(children[chosen]);
        Ok(chosen)
    }
    pub fn choose_shuffle_bag(
        &mut self,
        children: &[u32],
        weights: &[f64],
    ) -> AuraliaResult<usize> {
        if children.is_empty() || children.len() != weights.len() {
            return Err(AuraliaError::InvalidArgument(
                "children/weights mismatch".into(),
            ));
        }
        if self.bag_cursor >= self.shuffle_bag.len() {
            self.shuffle_bag = (0..children.len()).filter(|i| weights[*i] > 0.0).collect();
            if self.shuffle_bag.is_empty() {
                self.shuffle_bag = (0..children.len()).collect();
            }
            for i in (1..self.shuffle_bag.len()).rev() {
                let j = self.rng.uniform_index(i + 1)?;
                self.shuffle_bag.swap(i, j);
            }
            if self.history.contains(&children[self.shuffle_bag[0]]) {
                if let Some(pos) = (1..self.shuffle_bag.len())
                    .find(|i| !self.history.contains(&children[self.shuffle_bag[*i]]))
                {
                    self.shuffle_bag.swap(0, pos);
                } else {
                    self.history.clear();
                }
            }
            self.bag_cursor = 0;
        }
        let chosen = self.shuffle_bag[self.bag_cursor];
        self.bag_cursor += 1;
        self.remember(children[chosen]);
        Ok(chosen)
    }
    fn remember(&mut self, child: u32) {
        if self.avoid_last == 0 {
            return;
        }
        self.history.push_back(child);
        while self.history.len() > self.avoid_last {
            self.history.pop_front();
        }
    }
}
