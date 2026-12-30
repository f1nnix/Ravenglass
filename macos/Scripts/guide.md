# Orders get discounts

An order now carries its discounts, and [a rule](Sources/Billing/DiscountRule.swift:4-6) says how much each takes off. Decide whether **several discounts** may meet in one order.

## What a discount is

Begin with the rule: a percentage or a fixed sum. It never goes [below zero](Sources/Billing/DiscountRule.swift:11), whatever it says. The order only [keeps the list](Sources/Orders/Order.swift:7-8).

```changes
Sources/Billing/DiscountRule.swift
Sources/Orders/Order.swift:7-8
```

```remark problem Sources/Billing/DiscountRule.swift:11
A percentage above 100 gives zero, not an error. See [the rule](Sources/Billing/DiscountRule.swift:5).
```

## How an order goes on

Two steps are written anew:

- [the third](Sources/Orders/Order.swift:41-42) takes twenty inputs, and refuses none at all;
- the last one is one expression now.

```changes
Sources/Orders/Order.swift
```

```remark question Sources/Orders/Order.swift:42
What if the list is empty on purpose?
```

## Tidying up

Nothing here changes what the shop does.

```changes skim
Sources/Billing/Invoice.swift
Sources/Billing/Tax.swift
```
