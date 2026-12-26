```mermaid
flowchart LR
    A[Object Query] --> B[Depth Cross Attention]
    D[Depth Embedding] --> B
    B --> C[Add & Norm]
    C --> E[Self Attention]
    E --> F[Add & Norm]
    F --> G[Deformable Cross Attention]
    V[Visual Embedding] --> G
    G --> H[Add & Norm]
    H --> I[FFN]
    I --> J[Updated Query]
```

```mermaid
flowchart LR
    A[Object Query] --> B[Depth Cross Attention]
    D[Depth Embedding] --> B
    B --> C[Add & Norm]
    C --> E[Self Attention]
    E --> F[Add & Norm]
    F --> G[Deformable Cross Attention]
    V[Visual Embedding] --> G
    G --> H[Add & Norm]
    H --> I[FFN]
    I --> J[Updated Query]
```
