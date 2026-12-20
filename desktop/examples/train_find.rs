//! Offline training only. See the desktop README for the regeneration command.
//! Fit four linear scores by ridge regression on normalized Univo embeddings.
//! Only the resulting coefficients are embedded in the application.
use model2vec_rs::model::StaticModel;

fn main() {
    let model = StaticModel::from_bytes(
        include_bytes!("../resources/univo/tokenizer.json"),
        include_bytes!("../resources/univo/model.safetensors"),
        include_bytes!("../resources/univo/config.json"),
        Some(true),
    )
    .unwrap();
    let mut label = None;
    let mut samples = Vec::new();
    for line in include_str!("find-training.txt").lines() {
        if line.starts_with('[') {
            label = ["[overview]", "[person]", "[greeting]", "[search]"]
                .iter()
                .position(|&s| s == line);
            continue;
        }
        let mut x = model.encode_single(&line.to_lowercase());
        x.push(1.0); // intercept
        samples.push((x, label.expect("missing training label")));
    }

    // Full batches make the fit deterministic and independent of a random seed.
    let mut weights = [[0.0_f32; 129]; 4];
    for _ in 0..600 {
        let mut gradient = [[0.0_f32; 129]; 4];
        for (x, label) in &samples {
            for (class, w) in weights.iter().enumerate() {
                let score = w.iter().zip(x).map(|(a, b)| a * b).sum::<f32>();
                let error = score - f32::from(class == *label);
                for (g, value) in gradient[class].iter_mut().zip(x) {
                    *g += error * value;
                }
            }
        }
        for (w, g) in weights.iter_mut().flatten().zip(gradient.iter().flatten()) {
            *w -= 0.004 * (g + 0.60 * *w);
        }
    }
    println!("{weights:?}");
}
