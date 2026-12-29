use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::render::render_pattern;
use pattern_schema::PatternDefinition;
use std::fs;

fn main() {
    for name in ["skirt", "bodice", "trouser"] {
        let json = fs::read_to_string(format!("data/patterns/{name}.json")).unwrap();
        let def: PatternDefinition = serde_json::from_str(&json).unwrap();
        let options = EvaluationOptions::default();
        let _ = evaluate_pattern(&def, &options).unwrap();
        let render = render_pattern(&def, &options).unwrap();
        for piece in &render.pieces {
            for notch in &piece.notches {
                if let Some(frame) = &notch.frame {
                    let angle = frame.tangent.y.atan2(frame.tangent.x).to_degrees();
                    let inward = frame.inward.y.atan2(frame.inward.x).to_degrees();
                    println!(
                        "{}/{}/{} pos=({:.2},{:.2}) tangent_deg={:.2} inward_deg={:.2}",
                        name, piece.id, notch.point, frame.pos.x, frame.pos.y, angle, inward
                    );
                }
            }
        }
    }
}
