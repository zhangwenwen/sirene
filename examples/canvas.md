# Checkout

## Customer journey

```mermaid
flowchart LR
    Cart --> Checkout --> Receipt
```

## Order service

```dot
digraph {
    Orders -> Inventory
    Orders -> Payments
}
```

## Payment confirmation

```plantuml
@startuml
Customer -> Store: Pay
Store -> Bank: Authorize
Bank --> Store: Approved
Store --> Customer: Receipt
@enduml
```
