#!/bin/sh
# Takes the README's pictures anew, from the built app and a repository of
# invented content:
#   macos/build.sh && docs/pictures.sh
set -eu
cd "$(dirname "$0")"
app=$PWD/../macos/build/Ravenglass.app/Contents/MacOS/Ravenglass
work=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$work"' EXIT
shop=$work/northwind-shop
mkdir -p "$shop/src/cart" "$shop/src/checkout" "$shop/tests"
cd "$shop"
g() { git -c user.name=Alex -c user.email=alex@example.com -c commit.gpgsign=false "$@"; }

cat > src/cart/total.ts <<'TS'
import type { Cart, CartLine } from "./cart";
import { taxRate } from "./tax";

/** What the customer pays, in cents, line by line. */
export interface Total {
  goods: number;
  delivery: number;
  tax: number;
  due: number;
}

const FREE_DELIVERY_FROM = 50_00;
const DELIVERY = 4_95;

export function cartTotal(cart: Cart): Total {
  const goods = cart.lines.reduce((sum, line) => sum + line.price * line.count, 0);
  const delivery = goods > FREE_DELIVERY_FROM ? 0 : DELIVERY;
  const tax = Math.round((goods + delivery) * taxRate(cart.country));

  return { goods, delivery, tax, due: goods + delivery + tax };
}

/** Lines of the same article are shown as one. */
export function joinLines(lines: CartLine[]): CartLine[] {
  const joined = new Map<string, CartLine>();
  for (const line of lines) {
    const known = joined.get(line.article);
    if (known) known.count += line.count;
    else joined.set(line.article, line);
  }
  return [...joined.values()];
}

export function isEmpty(cart: Cart): boolean {
  return cart.lines.every((line) => line.count === 0);
}
TS
cat > src/cart/cart.ts <<'TS'
export interface CartLine {
  article: string;
  price: number;
  count: number;
}

export interface Cart {
  country: string;
  lines: CartLine[];
}
TS
cat > src/cart/tax.ts <<'TS'
const RATES: Record<string, number> = { DE: 0.19, FR: 0.2, NL: 0.21 };

export function taxRate(country: string): number {
  return RATES[country] ?? 0;
}
TS
cat > src/checkout/coupon.ts <<'TS'
/** The paper coupons of last spring. */
export function isCoupon(code: string): boolean {
  return /^SPRING-\d{4}$/.test(code);
}
TS
cat > src/checkout/payment.ts <<'TS'
import { cartTotal } from "../cart/total";
import type { Cart } from "../cart/cart";
import { isCoupon } from "./coupon";

export async function pay(cart: Cart, code?: string): Promise<string> {
  const { due } = cartTotal(cart);
  if (code && !isCoupon(code)) throw new Error("There is no such coupon");
  const answer = await fetch("/api/payments", { method: "POST", body: JSON.stringify({ due, code }) });
  return (await answer.json()).id;
}
TS
cat > tests/total.test.ts <<'TS'
import { expect, test } from "vitest";
import { cartTotal } from "../src/cart/total";

const mug = { article: "mug", price: 12_00, count: 2 };

test("a small order pays for its delivery", () => {
  expect(cartTotal({ country: "NL", lines: [mug] }).delivery).toBe(4_95);
});
TS
printf '{\n  "name": "northwind-shop",\n  "scripts": { "test": "vitest" }\n}\n' > package.json
g init -q -b main; g add -A
at() { GIT_AUTHOR_DATE="$1" GIT_COMMITTER_DATE="$1" g commit -q -m "$2"; }
ago() { date -v"-$1" +%Y-%m-%dT%H:%M:%S; }
at "$(ago 6d)" "Orders over 50 are delivered free"
g switch -q -c gift-cards

cat > src/cart/gift-card.ts <<'TS'
/** A card with money on it, which an order can use up in part. */
export interface GiftCard {
  code: string;
  left: number;
}

/** How much of the sum the card pays. */
export function covers(card: GiftCard | undefined, sum: number): number {
  return card ? Math.min(card.left, sum) : 0;
}
TS
g add -A; at "$(ago 50M)" "Gift cards know how much is left on them"
python3 - <<'P'
p = "src/cart/total.ts"
s = open(p).read()
def put(old, new):
    global s
    assert old in s, old
    s = s.replace(old, new)
put('import { taxRate } from "./tax";\n', 'import { covers, type GiftCard } from "./gift-card";\nimport { taxRate } from "./tax";\n')
put("  tax: number;\n", "  tax: number;\n  /** Paid with a gift card. */\n  card: number;\n")
put("cartTotal(cart: Cart)", "cartTotal(cart: Cart, giftCard?: GiftCard)")
put("goods > FREE", "goods >= FREE")
put("  return { goods, delivery, tax, due: goods + delivery + tax };\n", "  // Tax is owed on the whole order, however it is paid.\n  const sum = goods + delivery + tax;\n  const card = covers(giftCard, sum);\n\n  return { goods, delivery, tax, card, due: sum - card };\n")
put("    if (known) known.count += line.count;\n    else joined.set(line.article, line);\n", "    joined.set(line.article, { ...line, count: line.count + (known?.count ?? 0) });\n")
open(p, "w").write(s)
P
g add -A; at "$(ago 32M)" "An order can be paid with a gift card"
cat > src/checkout/payment.ts <<'TS'
import type { GiftCard } from "../cart/gift-card";
import { cartTotal } from "../cart/total";
import type { Cart } from "../cart/cart";

export async function pay(cart: Cart, giftCard?: GiftCard): Promise<string> {
  const { due, card } = cartTotal(cart, giftCard);
  const body = JSON.stringify({ due, card, code: giftCard?.code });
  const answer = await fetch("/api/payments", { method: "POST", body });
  return (await answer.json()).id;
}
TS
rm src/checkout/coupon.ts
g add -A; at "$(ago 8M)" "Coupons are gone"
cat >> tests/total.test.ts <<'TS'

test("a gift card pays what is left on it", () => {
  const total = cartTotal({ country: "NL", lines: [mug] }, { code: "A1", left: 10_00 });
  expect(total.card).toBe(10_00);
});
TS

cat > "$work/guide.md" <<'MD'
# Gift cards pay for an order

A card pays [what is left on it](src/cart/gift-card.ts:8-10), and the customer owes the rest. The paper coupons are gone. Decide whether tax is owed on what a card pays.

## What a card is

A code and the money that is left. It never pays [more than there is](src/cart/gift-card.ts:9).

```changes
src/cart/gift-card.ts
```

## The sum of an order

Begin with [how the card is taken off](src/cart/total.ts:23-25): after the tax, not before. Free delivery now begins [at 50, not above it](src/cart/total.ts:20), which nobody asked for.

```changes
src/cart/total.ts
tests/total.test.ts
```

```remark problem src/cart/total.ts:20
An order of exactly 50 was charged for its delivery before. Is this meant?
```

## The way to the bank

```changes
src/checkout/
```

```remark question src/checkout/payment.ts:8
Who takes the money off the card, if the payment fails after this?
```
MD

cat > "$work/script" <<S
open $shop
size 1280 820
light light
key return
wait
until path src/cart/gift-card.ts
key return
until path src/cart/total.ts
wait
key j j j o
wait
shot featured-image
light dark
shot featured-image-dark
key o
do chooseRange:
wait
shot range-dark
light light
shot range
key esc
tell guide set $work/guide.md
expect guided true
wait
shot guide
light dark
shot guide-dark
S
RAVENGLASS_SCRIPT="$work/script" RAVENGLASS_SUPPORT="$work/support" RAVENGLASS_SHOTS="${OUT:-$OLDPWD}" "$app"
