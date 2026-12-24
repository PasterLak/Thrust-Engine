use crate::Graph;
use std::fmt::Write;
use thrust_gpu::UsageSet;

fn names(set: UsageSet) -> String {
    let names: Vec<_> = set.iter().map(|usage| format!("\"{usage:?}\"")).collect();
    names.join(", ")
}

impl<W> Graph<W> {
    pub fn describe(&self) -> String {
        let Some(plan) = self.plans.first() else {
            return "{}".into();
        };
        let levels: Vec<_> = plan
            .levels
            .iter()
            .map(|level| {
                let passes: Vec<_> = plan.steps[level.steps.start as usize..level.steps.end as usize]
                    .iter()
                    .map(|step| format!("\"{}\"", self.passes[*step as usize].name))
                    .collect();
                format!(
                    "    {{ \"after\": [{}], \"before\": [{}], \"passes\": [{}] }}",
                    names(level.before),
                    names(level.after),
                    passes.join(", ")
                )
            })
            .collect();
        let images: Vec<_> = plan
            .spans
            .iter()
            .map(|span| {
                let block = &self.blocks[span.transient as usize];
                let mut line = String::new();
                let _ = write!(
                    line,
                    "    {{ \"image\": {}, \"levels\": [{}, {}], \"offset\": {}, \"bytes\": {} }}",
                    self.transients[span.transient as usize].image.slot(),
                    span.first,
                    span.last,
                    block.offset.unwrap_or(0),
                    block.bytes
                );
                line
            })
            .collect();
        format!(
            "{{\n  \"levels\": [\n{}\n  ],\n  \"transient_bytes\": {},\n  \"transients\": [\n{}\n  ]\n}}",
            levels.join(",\n"),
            self.heap_bytes,
            images.join(",\n")
        )
    }
}
