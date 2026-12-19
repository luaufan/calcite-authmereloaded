use crate::context::SamplerContext;
use crate::sampler::point::select;
use crate::sampler::{Node, NodeId, Program};
use crate::volume::Volume;

type Wanted<'m> = Option<&'m [bool]>;

#[inline(always)]
pub(super) fn all_match(values: &[f32], pred: impl Fn(f32) -> bool) -> bool {
    !values.is_empty() && pred(values[0]) && values.iter().all(|&v| pred(v))
}

impl Program {
    #[inline]
    pub(crate) fn is_zero_external(&self, ctx: &SamplerContext, id: NodeId, volume: &Volume) -> bool {
        match &self.nodes[id as usize] {
            Node::External(field, fallback) if *fallback == 0.0 => {
                ctx.field(*field).is_none_or(|sampler| sampler.is_zero_in(volume))
            }
            _ => false,
        }
    }

    pub(crate) fn combine_volume(
        &self,
        ctx: &mut SamplerContext,
        id: NodeId,
        out: &mut [f32],
        volume: &Volume,
        mask: Wanted,
    ) {
        match &self.nodes[id as usize] {
            Node::Zip(left, right, op) => {
                self.zip_volume(ctx, [*left, *right], out, (volume, mask), |value, right| op.apply(value, right));
            }
            Node::Add(left, right) => {
                if self.is_zero_external(ctx, *right, volume) {
                    return self.sample_wanted(ctx, *left, out, volume, mask);
                }
                if self.is_zero_external(ctx, *left, volume) {
                    return self.sample_wanted(ctx, *right, out, volume, mask);
                }
                self.zip_volume(ctx, [*left, *right], out, (volume, mask), |value, right| value + right);
            }
            Node::Sub(left, right) => {
                self.zip_volume(ctx, [*left, *right], out, (volume, mask), |value, right| value + -right);
            }
            Node::Mul(left, right) => {
                self.zero_short_circuit_volume(ctx, [*left, *right], out, (volume, mask), |a, b| a * b);
            }
            Node::Div(left, right) => {
                self.zero_short_circuit_volume(ctx, [*left, *right], out, (volume, mask), |a, b| a / b);
            }
            Node::Min(left, right, right_min) => {
                let bound = *right_min;
                self.extrema_volume(ctx, [*left, *right], out, (volume, mask), |v| v <= bound, |second, v| second < v);
            }
            Node::Max(left, right, right_max) => {
                let bound = *right_max;
                self.extrema_volume(ctx, [*left, *right], out, (volume, mask), |v| v >= bound, |second, v| second > v);
            }
            Node::LerpConstFirst(alpha, first, second) => {
                self.sample_wanted(ctx, *alpha, out, volume, mask);
                if mask.is_none() && !out.is_empty() {
                    if self.skippable(ctx, *second) && all_match(out, |a| a == 0.0) {
                        out.fill(*first);
                        return;
                    }
                    if all_match(out, |a| a == 1.0) {
                        self.sample_wanted(ctx, *second, out, volume, None);
                        return;
                    }
                }
                let mut seconds = ctx.take(volume.len());
                if self.sample_branch(ctx, *second, &mut seconds, (volume, mask), (&*out, |alpha| alpha != 0.0)) {
                    lerp_const_first_slice(out, *first, &seconds);
                } else {
                    out.fill(*first);
                }
                ctx.give(seconds);
            }
            Node::LerpConstSecond(alpha, first, second) => {
                self.sample_wanted(ctx, *alpha, out, volume, mask);
                if mask.is_none() && !out.is_empty() {
                    if self.skippable(ctx, *first) && all_match(out, |a| a == 1.0) {
                        out.fill(*second);
                        return;
                    }
                    if all_match(out, |a| a == 0.0) {
                        self.sample_wanted(ctx, *first, out, volume, None);
                        return;
                    }
                }
                let mut firsts = ctx.take(volume.len());
                if self.sample_branch(ctx, *first, &mut firsts, (volume, mask), (&*out, |alpha| alpha != 1.0)) {
                    lerp_const_second_slice(out, &firsts, *second);
                } else {
                    out.fill(*second);
                }
                ctx.give(firsts);
            }
            Node::Lerp(alpha, first, second) => {
                self.sample_wanted(ctx, *alpha, out, volume, mask);
                if mask.is_none() && !out.is_empty() {
                    if self.skippable(ctx, *second) && all_match(out, |a| a == 0.0) {
                        self.sample_wanted(ctx, *first, out, volume, None);
                        return;
                    }
                    if self.skippable(ctx, *first) && all_match(out, |a| a == 1.0) {
                        self.sample_wanted(ctx, *second, out, volume, None);
                        return;
                    }
                }
                let mut firsts = ctx.take(volume.len());
                let ran_first = self.sample_branch(ctx, *first, &mut firsts, (volume, mask), (&*out, |alpha| alpha != 1.0));
                if !ran_first {
                    ctx.give(firsts);
                    self.sample_wanted(ctx, *second, out, volume, mask);
                    return;
                }
                let mut seconds = ctx.take(volume.len());
                let ran_second = self.sample_branch(ctx, *second, &mut seconds, (volume, mask), (&*out, |alpha| alpha != 0.0));
                if !ran_second {
                    out.copy_from_slice(&firsts);
                } else {
                    lerp_slice(out, &firsts, &seconds);
                }
                ctx.give(seconds);
                ctx.give(firsts);
            }
            Node::RangeChoice {
                input,
                min,
                max,
                in_range,
                out_of_range,
            } => {
                let (min, max) = (*min, *max);
                let inside = |input: f32| input >= min && input < max;
                let mut inputs = ctx.take(volume.len());
                self.sample_wanted(ctx, *input, &mut inputs, volume, mask);
                if mask.is_none() && !inputs.is_empty() {
                    if self.skippable(ctx, *out_of_range) && all_match(&inputs, inside) {
                        self.sample_wanted(ctx, *in_range, out, volume, None);
                        ctx.give(inputs);
                        return;
                    }
                    if self.skippable(ctx, *in_range) && all_match(&inputs, |v| !inside(v)) {
                        self.sample_wanted(ctx, *out_of_range, out, volume, None);
                        ctx.give(inputs);
                        return;
                    }
                }
                let ran_in = self.sample_branch(ctx, *in_range, out, (volume, mask), (&inputs, inside));
                if !ran_in {
                    self.sample_wanted(ctx, *out_of_range, out, volume, mask);
                    ctx.give(inputs);
                    return;
                }
                let mut outside = ctx.take(volume.len());
                if self.sample_branch(ctx, *out_of_range, &mut outside, (volume, mask), (&inputs, |v| !inside(v))) {
                    for ((value, &input), &outside) in out.iter_mut().zip(&inputs).zip(&outside) {
                        *value = if input >= min && input < max { *value } else { outside };
                    }
                }
                ctx.give(outside);
                ctx.give(inputs);
            }
            Node::IntervalSelectSingle {
                input,
                threshold,
                below,
                above,
            } => {
                let threshold = *threshold;
                self.sample_wanted(ctx, *input, out, volume, mask);
                if mask.is_none() && !out.is_empty() {
                    if self.skippable(ctx, *above) && all_match(out, |v| v < threshold) {
                        self.sample_wanted(ctx, *below, out, volume, None);
                        return;
                    }
                    if self.skippable(ctx, *below) && all_match(out, |v| !(v < threshold)) {
                        self.sample_wanted(ctx, *above, out, volume, None);
                        return;
                    }
                }
                let mut belows = ctx.take(volume.len());
                let ran_below = self.sample_branch(ctx, *below, &mut belows, (volume, mask), (&*out, |value| value < threshold));
                if !ran_below {
                    ctx.give(belows);
                    self.sample_wanted(ctx, *above, out, volume, mask);
                    return;
                }
                let mut aboves = ctx.take(volume.len());
                let chosen = |value: f32| value >= threshold || value.is_nan();
                if self.sample_branch(ctx, *above, &mut aboves, (volume, mask), (&*out, chosen)) {
                    for ((value, &below), &above) in out.iter_mut().zip(&belows).zip(&aboves) {
                        *value = if *value < threshold { below } else { above };
                    }
                } else {
                    out.copy_from_slice(&belows);
                }
                ctx.give(aboves);
                ctx.give(belows);
            }
            Node::IntervalSelect {
                input,
                thresholds,
                functions,
            } => {
                self.sample_wanted(ctx, *input, out, volume, mask);
                let mut buffers = Vec::with_capacity(functions.len());
                for (index, function) in functions.iter().enumerate() {
                    let mut buffer = ctx.take(volume.len());
                    let chosen = |value: f32| select(thresholds, value) == index;
                    self.sample_branch(ctx, *function, &mut buffer, (volume, mask), (&*out, chosen));
                    buffers.push(buffer);
                }
                for (index, value) in out.iter_mut().enumerate() {
                    *value = buffers[select(thresholds, *value)][index];
                }
                for buffer in buffers.into_iter().rev() {
                    ctx.give(buffer);
                }
            }
            node => unreachable!("{node:?} is not a combining sampler"),
        }
    }

    #[inline(always)]
    fn zero_short_circuit_volume(
        &self,
        ctx: &mut SamplerContext,
        [left, right]: [NodeId; 2],
        out: &mut [f32],
        (volume, mask): (&Volume, Wanted),
        op: impl Fn(f32, f32) -> f32,
    ) {
        self.sample_wanted(ctx, left, out, volume, mask);
        if out.is_empty() {
            return;
        }
        if mask.is_none() && self.skippable(ctx, right) && all_match(out, |v| v == 0.0) {
            out.fill(0.0);
            return;
        }
        let mut seconds = ctx.take(volume.len());
        if self.sample_branch(ctx, right, &mut seconds, (volume, mask), (&*out, |v| v != 0.0)) {
            for (value, &second) in out.iter_mut().zip(&seconds) {
                let v = *value;
                *value = if v == 0.0 { 0.0 } else { op(v, second) };
            }
        } else if mask.is_none() {
            out.fill(0.0);
        } else {
            for value in out.iter_mut() {
                if *value == 0.0 {
                    *value = 0.0;
                }
            }
        }
        ctx.give(seconds);
    }

    #[inline(always)]
    fn extrema_volume(
        &self,
        ctx: &mut SamplerContext,
        [left, right]: [NodeId; 2],
        out: &mut [f32],
        (volume, mask): (&Volume, Wanted),
        left_wins: impl Fn(f32) -> bool,
        take_right: impl Fn(f32, f32) -> bool,
    ) {
        self.sample_wanted(ctx, left, out, volume, mask);
        if out.is_empty() {
            return;
        }
        if mask.is_none() && self.skippable(ctx, right) && all_match(out, &left_wins) {
            return;
        }
        let mut seconds = ctx.take(volume.len());
        if self.sample_branch(ctx, right, &mut seconds, (volume, mask), (&*out, |v| !left_wins(v))) {
            for (value, &second) in out.iter_mut().zip(&seconds) {
                let v = *value;
                if !left_wins(v) && take_right(second, v) {
                    *value = second;
                }
            }
        }
        ctx.give(seconds);
    }

    pub(super) fn sample_branch(
        &self,
        ctx: &mut SamplerContext,
        branch: NodeId,
        out: &mut [f32],
        (volume, mask): (&Volume, Wanted),
        (selector, chosen): (&[f32], impl Fn(f32) -> bool),
    ) -> bool {
        let skippable = self.skippable(ctx, branch);
        if !self.maskable(branch) {
            let any = if !skippable {
                true
            } else {
                match mask {
                    None => selector.iter().any(|&value| chosen(value)),
                    Some(mask) => selector.iter().zip(mask).any(|(&value, &parent)| parent && chosen(value)),
                }
            };
            if any {
                self.sample_volume(ctx, branch, out, volume);
            }
            return any;
        }
        let mut wanted = ctx.take_mask(volume.len());
        let mut any = false;
        let mut all = true;
        match mask {
            None => {
                for (wanted, value) in wanted.iter_mut().zip(selector) {
                    let take = chosen(*value);
                    *wanted = take;
                    any |= take;
                    all &= take;
                }
            }
            Some(mask) => {
                for ((wanted, value), parent) in wanted.iter_mut().zip(selector).zip(mask) {
                    let take = *parent && chosen(*value);
                    *wanted = take;
                    any |= take;
                    all &= take;
                }
            }
        }
        if any || !skippable {
            let effective = if all { None } else { Some(wanted.as_slice()) };
            self.sample_wanted(ctx, branch, out, volume, effective);
        }
        ctx.give_mask(wanted);
        any
    }

    #[inline(always)]
    fn zip_volume(
        &self,
        ctx: &mut SamplerContext,
        [first, second]: [NodeId; 2],
        out: &mut [f32],
        (volume, mask): (&Volume, Wanted),
        op: impl Fn(f32, f32) -> f32,
    ) {
        self.sample_wanted(ctx, first, out, volume, mask);
        let mut seconds = ctx.take(volume.len());
        self.sample_wanted(ctx, second, &mut seconds, volume, mask);
        for (value, &second) in out.iter_mut().zip(&seconds) {
            *value = op(*value, second);
        }
        ctx.give(seconds);
    }
}

pub(super) fn lerp_const_first_slice(out: &mut [f32], first: f32, seconds: &[f32]) {
    for (o, &s) in out.iter_mut().zip(seconds) {
        let a = *o;
        let lerped = first + a * (s - first);
        let v = if a == 1.0 { s } else { lerped };
        *o = if a == 0.0 { first } else { v };
    }
}

fn lerp_const_second_slice(out: &mut [f32], firsts: &[f32], second: f32) {
    for (o, &f) in out.iter_mut().zip(firsts) {
        let a = *o;
        let lerped = f + a * (second - f);
        let v = if a == 1.0 { second } else { lerped };
        *o = if a == 0.0 { f } else { v };
    }
}

fn lerp_slice(out: &mut [f32], firsts: &[f32], seconds: &[f32]) {
    for ((o, &f), &s) in out.iter_mut().zip(firsts).zip(seconds) {
        let a = *o;
        let lerped = f + a * (s - f);
        let v = if a == 1.0 { s } else { lerped };
        *o = if a == 0.0 { f } else { v };
    }
}
