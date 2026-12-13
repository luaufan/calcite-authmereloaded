use calcite_items::ItemStack;

use crate::ToolTest;
use crate::conditions::tool_matches;

#[derive(Default)]
pub struct Counters(Vec<i32>);

impl Counters {
    pub fn add(&mut self) -> usize {
        self.0.push(0);
        self.0.len() - 1
    }

    pub fn value(&self, counter: usize) -> i32 {
        self.0[counter]
    }
}

#[derive(Clone, Copy)]
enum Step<'t> {
    Filter(&'t ToolTest),
    Limit(i32, usize),
    Track(usize),
}

#[derive(Clone)]
pub struct Selector<'t> {
    steps: Vec<Step<'t>>,
}

impl<'t> Selector<'t> {
    pub fn any() -> Selector<'t> {
        Selector { steps: Vec::new() }
    }

    pub fn tracking(counter: usize) -> Selector<'t> {
        Selector { steps: vec![Step::Track(counter)] }
    }

    pub fn try_select(&self, stack: &ItemStack, counters: &mut Counters) -> bool {
        for step in self.steps.iter().rev() {
            match *step {
                Step::Filter(filter) => {
                    if !tool_matches(filter, stack) {
                        return false;
                    }
                }
                Step::Limit(limit, counter) => {
                    if counters.0[counter] >= limit {
                        return false;
                    }
                    counters.0[counter] += 1;
                }
                Step::Track(counter) => counters.0[counter] += 1,
            }
        }
        true
    }

    pub fn filter<'u>(&self, filter: &'u ToolTest) -> Selector<'u>
    where
        't: 'u,
    {
        let mut steps: Vec<Step<'u>> = self.steps.clone();
        steps.push(Step::Filter(filter));
        Selector { steps }
    }

    pub fn limit(&self, limit: i32, counters: &mut Counters) -> Selector<'t> {
        let mut steps = self.steps.clone();
        steps.push(Step::Limit(limit, counters.add()));
        Selector { steps }
    }
}
