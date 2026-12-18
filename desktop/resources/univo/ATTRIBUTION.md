# Univo multilingual 128D int8 embeddings

The model weights, tokenizer and configuration are redistributed unchanged from
[Univo’s pinned release](https://huggingface.co/univo-models/static-similarity-mrl-multilingual-int8-128/tree/ee7c2cb71e6948246b2bf45ef47083d215d69f2a).
The [original Sentence Transformers model](https://huggingface.co/sentence-transformers/static-similarity-mrl-multilingual-v1/tree/b68f4122911bcffcd6e1f695f2d99cd6788972d8)
and the Univo conversion both use the Apache License 2.0. The license text accompanies these files.

## Attribution from the Univo model card

Apache License 2.0; see `LICENSE`. The original model is © its authors, the Sentence Transformers team, published as `sentence-transformers/static-similarity-mrl-multilingual-v1`, and its approach is described in the post [Train 400x faster Static Embedding Models with Sentence Transformers](https://huggingface.co/blog/static-embeddings). Univo itself is MIT-licensed; this license covers only the files in this repository.

## Changes made by Univo, from its model card

The original model is licensed under Apache-2.0, and so is this copy. The following changes were made to the original files of commit `b68f4122911bcffcd6e1f695f2d99cd6788972d8`:

- **Layout.** `0_StaticEmbedding/model.safetensors` and `0_StaticEmbedding/tokenizer.json` become `model.safetensors` and `tokenizer.json`, and a `config.json` is added. The tensor `embedding.weight` is renamed `embeddings`.
- **Quantization.** The float32 weights become int8, following Model2Vec's recipe. One scale is taken for the whole matrix (the largest magnitude divided by 127). Each value is rounded through float16 and clipped to [-127, 127]. The scale is not stored, since cosine similarity ignores it.
- **Truncation.** Only the first 128 of the 1,024 dimensions are kept. The original was trained with Matryoshka representation learning, so its leading dimensions carry the most information.
- **Tokenizer.** Truncation at 512 tokens is enabled. The vocabulary (105,879 tokens, multilingual BERT, uncased) and the normalization are unchanged.
