use crate::context::SamplerContext;
use crate::sampler::combine::{all_match, lerp_const_first_slice};
use crate::sampler::point::squeeze;
use crate::sampler::{Node, NodeId, Program};
use crate::volume::Volume;

impl Program {
    pub(crate) fn sample_density_sign_only(
        &self,
        ctx: &mut SamplerContext,
        id: NodeId,
        out: &mut [f32],
        volume: &Volume,
    ) -> bool {
        let mut root = id;
        loop {
            match &self.nodes[root as usize] {
                Node::Add(left, right) if self.is_zero_external(ctx, *right, volume) => root = *left,
                Node::Add(left, right) if self.is_zero_external(ctx, *left, volume) => root = *right,
                _ => break,
            }
        }
        if let Node::Min(left, right, _) = &self.nodes[root as usize] {
            if self.sample_or_all_nonpositive(ctx, *left, out, volume) || out.is_empty() {
                return true;
            }
            let mut seconds = ctx.take(volume.len());
            if self.sample_branch(ctx, *right, &mut seconds, (volume, None), (&*out, |v| v > 0.0)) {
                for (value, &second) in out.iter_mut().zip(&seconds) {
                    let v = *value;
                    if v > 0.0 && second < v {
                        *value = second;
                    }
                }
            }
            ctx.give(seconds);
            return false;
        }
        self.sample_or_all_nonpositive(ctx, root, out, volume)
    }

    pub(crate) fn sample_or_all_nonpositive(
        &self,
        ctx: &mut SamplerContext,
        id: NodeId,
        out: &mut [f32],
        volume: &Volume,
    ) -> bool {
        match &self.nodes[id as usize] {
            Node::Add(left, right) if self.is_zero_external(ctx, *right, volume) => {
                self.sample_or_all_nonpositive(ctx, *left, out, volume)
            }
            Node::Add(left, right) if self.is_zero_external(ctx, *left, volume) => {
                self.sample_or_all_nonpositive(ctx, *right, out, volume)
            }
            Node::Min(left, right, right_min) => {
                let right_min = *right_min;
                if self.sample_or_all_nonpositive(ctx, *left, out, volume) {
                    return true;
                }
                if all_match(out, |v| v <= 0.0) {
                    return true;
                }
                if all_match(out, |v| v <= right_min) {
                    return false;
                }
                let mut seconds = ctx.take(volume.len());
                if self.sample_branch(ctx, *right, &mut seconds, (volume, None), (&*out, |v| !(v <= right_min))) {
                    for (value, &second) in out.iter_mut().zip(&seconds) {
                        let v = *value;
                        if !(v <= right_min) && second < v {
                            *value = second;
                        }
                    }
                }
                ctx.give(seconds);
                false
            }
            Node::Squeeze(input) => {
                if self.sample_or_all_nonpositive(ctx, *input, out, volume) {
                    return true;
                }
                for value in out.iter_mut() {
                    *value = squeeze(*value);
                }
                false
            }
            Node::ConstMul(input, constant) if *constant > 0.0 => {
                if self.sample_or_all_nonpositive(ctx, *input, out, volume) {
                    return true;
                }
                let c = *constant;
                for value in out.iter_mut() {
                    *value *= c;
                }
                false
            }
            Node::BlendDensity(input) if ctx.blender().is_none() => {
                self.sample_or_all_nonpositive(ctx, *input, out, volume)
            }
            Node::LerpConstFirst(alpha, first, second) => {
                let first = *first;
                self.sample_volume(ctx, *alpha, out, volume);
                if all_match(out, |a| a == 0.0) {
                    if first <= 0.0 {
                        return true;
                    }
                    out.fill(first);
                    return false;
                }
                if all_match(out, |a| a == 1.0) {
                    return self.sample_or_all_nonpositive(ctx, *second, out, volume);
                }
                if first <= 0.0 && all_match(out, |a| (0.0..=1.0).contains(&a)) {
                    let mut seconds = ctx.take(volume.len());
                    if self.sample_or_all_nonpositive(ctx, *second, &mut seconds, volume) {
                        ctx.give(seconds);
                        return true;
                    }
                    lerp_const_first_slice(out, first, &seconds);
                    ctx.give(seconds);
                    return false;
                }
                let mut seconds = ctx.take(volume.len());
                if self.sample_branch(ctx, *second, &mut seconds, (volume, None), (&*out, |alpha| alpha != 0.0)) {
                    lerp_const_first_slice(out, first, &seconds);
                } else {
                    out.fill(first);
                }
                ctx.give(seconds);
                false
            }
            Node::RangeChoice {
                input,
                min,
                max,
                in_range,
                out_of_range,
            } => {
                let (min, max) = (*min, *max);
                let inside = |v: f32| v >= min && v < max;
                let mut inputs = ctx.take(volume.len());
                self.sample_volume(ctx, *input, &mut inputs, volume);
                if all_match(&inputs, inside) {
                    ctx.give(inputs);
                    return self.sample_or_all_nonpositive(ctx, *in_range, out, volume);
                }
                if all_match(&inputs, |v| !inside(v)) {
                    ctx.give(inputs);
                    return self.sample_or_all_nonpositive(ctx, *out_of_range, out, volume);
                }
                self.sample_branch(ctx, *in_range, out, (volume, None), (&inputs, inside));
                let mut outside = ctx.take(volume.len());
                if self.sample_branch(ctx, *out_of_range, &mut outside, (volume, None), (&inputs, |v| !inside(v))) {
                    for ((value, &input), &outside) in out.iter_mut().zip(&inputs).zip(&outside) {
                        *value = if input >= min && input < max { *value } else { outside };
                    }
                }
                ctx.give(outside);
                ctx.give(inputs);
                false
            }
            Node::Upscale { input, upscaler } => {
                self.upscaled_or_all_nonpositive(ctx, *input, upscaler, out, volume)
            }
            _ => {
                self.sample_volume(ctx, id, out, volume);
                all_match(out, |v| v <= 0.0)
            }
        }
    }
}
