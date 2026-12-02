# 08 - Search Quality Audit

The existing search stack includes PostgreSQL BM25/vector retrieval, RRF, MMR,
reranking, embeddings and Qrel evaluation. P0 does not replace it.

P5 work will use a real or user-reviewed corpus and report Recall@K, MRR,
NDCG@K, MAP, latency and resource consumption. AI prelabels may assist review
but must not create the final Ground Truth.
