#!/bin/sh
# A repository of invented content for looking at the app: a branch with
# commits, main merged into it, files not committed yet.
set -eu
rm -rf "$1"; mkdir -p "$1"; cd "$1"
g() { git -c user.name=Ann -c user.email=ann@example.com -c commit.gpgsign=false "$@"; }
g init -q -b main
mkdir -p Sources/Orders Sources/Billing Tests docs
python3 - <<'P'
import textwrap
def swift(name, n):
    out=[f"import Foundation\n\n/// {name}: what the shop knows of it.\nstruct {name} {{\n    let id: UUID\n    var total: Decimal = 0\n"]
    for i in range(n):
        out.append(f'''
    /// Step {i} of the way an order goes.
    func step{i}(_ input: [Int], limit: Int = {10+i}) throws -> String {{
        guard input.count < limit else {{ throw OrderError.tooMany(input.count) }}
        var result = ""
        for value in input where value % {i+2} == 0 {{
            result += "\\(value), "
        }}
        return result.isEmpty ? "none" : result
    }}
''')
    out.append("}\n"); return "".join(out)
for p,n in [("Sources/Orders/Order.swift",12),("Sources/Orders/OrderList.swift",8),("Sources/Billing/Invoice.swift",10),("Sources/Billing/Discount.swift",4),("Sources/Billing/Tax.swift",3),("Tests/OrderTests.swift",5)]:
    open(p,"w").write(swift(p.split("/")[-1][:-6],n))
import os
for folder in ["Assets/icons", "Assets/sounds", "Sources/Zones"]:
    os.makedirs(folder)
    for i in range(30): open(f"{folder}/part{i}.txt","w").write(f"part {i}\n")
open("docs/README.md","w").write("# Shop\n\nHow orders are made.\n\n- first\n- second\n")
open("Package.swift","w").write("// swift-tools-version: 6.0\nimport PackageDescription\n\nlet package = Package(name: \"Shop\")\n")
P
g add -A; g commit -q -m "Orders and invoices"
g switch -q -c discounts
python3 - <<'P'
p="Sources/Orders/Order.swift"; s=open(p).read()
s=s.replace("    var total: Decimal = 0\n","    var total: Decimal = 0\n    /// Taken off before the tax.\n    var discounts: [Discount] = []\n")
s=s.replace("func step3(_ input: [Int], limit: Int = 13) throws -> String {\n        guard input.count < limit else { throw OrderError.tooMany(input.count) }","func step3(_ input: [Int], limit: Int = 20) throws -> String {\n        guard input.count <= limit, !input.isEmpty else { throw OrderError.tooMany(input.count) }")
s=s.replace("""        for value in input where value % 9 == 0 {
            result += "\\(value), "
        }
        return result.isEmpty ? "none" : result
""","""        return input.filter { $0 % 9 == 0 }.map(String.init).joined(separator: ", ")
""")
open(p,"w").write(s)
P
g commit -qam "Orders have discounts"
g switch -q main; printf 'x\n' > docs/theirs.md; g add -A; g commit -q -m "Not ours"; g switch -q discounts; g merge -q --no-edit main
python3 - <<'P'
open("Sources/Billing/DiscountRule.swift","w").write('''import Foundation

/// Which orders get a discount, and how much of it.
enum DiscountRule {
    case percent(Decimal)
    case fixed(Decimal)

    // Never below zero, whatever the rule says.
    func apply(to total: Decimal) -> Decimal {
        switch self {
        case let .percent(p): return max(0, total * (100 - p) / 100)
        case let .fixed(sum): return max(0, total - sum)
        }
    }
}
''')
p="Sources/Billing/Invoice.swift"; s=open(p).read()
s=s.replace("    /// Step 2 of the way an order goes.\n","    /// The sum a customer sees, with every discount that was applied to the order and with the tax of the country it is sent to.\n")
s=s.replace("var result = \"\"","var result = String()",5)
i=s.index("    /// Step 6"); j=s.index("    /// Step 7"); s=s[:i]+s[j:]
open(p,"w").write(s)
import os; os.remove("Sources/Billing/Tax.swift")
os.rename("Tests/OrderTests.swift","Tests/OrderFlowTests.swift")
s=open("Tests/OrderFlowTests.swift").read().replace("step1","firstStep"); open("Tests/OrderFlowTests.swift","w").write(s)
P
