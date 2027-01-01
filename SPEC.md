# constraint-governor certificate chain, format 3

This is enough to write an independent verifier without reading the
crate. `tests/vectors/chain-v3.log` is a conforming log; it must verify
against the head
`6:ed350f52e4e30f9aa66537834444779b6a69e9dd125daefcb29c255704d7684e`,
and its genesis digest is
`82913b3a902c1b65efefe28b123f6f27011c672b4d5679eda5fe897369f43b3d`.

## Notation

* `H(x)` is SHA-256 (FIPS 180-4).
* `u64(v)` is the 8-byte little-endian encoding of an unsigned integer.
* `f64(v)` is `u64` of the IEEE-754 binary64 bit pattern of `v`
  (so `-0.0` and `0.0` encode differently).
* `||` is byte concatenation. Tags are ASCII and include a trailing NUL.

## Configuration

`n >= 1` resources; `cap[r]` finite, `>= 0`; `floor[r]` finite with
`0 <= floor[r] <= cap[r]`; `deadband` finite, `>= 0`. Unless every
resource has `floor == cap`, some resource must satisfy
`cap[r] - floor[r] > deadband * cap[r]` (otherwise no tick could ever
reallocate and the configuration is rejected).

## Genesis digest

```
G = H( "constraint-governor/v3/genesis\0"
       || u64(n)
       || f64(cap[0]) || ... || f64(cap[n-1])
       || f64(floor[0]) || ... || f64(floor[n-1])
       || f64(deadband) )
```

The head of the empty chain is tick 0 with hash `G`.

## Certificate

Fields: `tick` (u64, first is 1), `prev` (32 bytes), `demand[n]`,
`allocation[n]` (f64), `refused[n]` (bool), `reallocated` (bool),
`refusals_total`, `reallocations_total` (u64), `hash` (32 bytes).

```
hash = H( "constraint-governor/v3/record\0"
          || prev
          || u64(tick)
          || u64(len(demand)) || u64(len(allocation)) || u64(len(refused))
          || f64(demand[0]) || ... || f64(demand[n-1])
          || f64(allocation[0]) || ... || f64(allocation[n-1])
          || byte(refused[0]) || ... || byte(refused[n-1])
          || byte(reallocated)
          || u64(refusals_total)
          || u64(reallocations_total) )
```

where `byte(false) = 0x00`, `byte(true) = 0x01`.

## The rule (one tick)

State: `alloc[n]`, initially `floor`; totals initially 0. Demand values
must be finite.

```
target(r, d) = c          if f > c        where f = (d > floor[r] ? d : floor[r])
               f          otherwise             c = cap[r]
refused[r]   = demand[r] > cap[r]
reallocated  = exists r: |target(r, demand[r]) - alloc[r]| > deadband * cap[r]
if reallocated: alloc[r] = target(r, demand[r]) for every r
refusals_total      += count of refused[r]
reallocations_total += 1 if reallocated
```

Comparisons are IEEE-754 (`-0.0 > 0.0` is false, so a demand of `-0.0`
targets the floor's own bits). Use exactly these comparisons, not a
library `max`/`min`, whose choice between `-0.0` and `0.0` is
unspecified: allocations are compared bit for bit.

## Verifying

Given the configuration, the certificates in order and an anchored head
`(T, A)`, start from `(tick 0, G)` and the initial state. For each
certificate, in this order, the first failing check is the verdict for
that certificate's position:

1. `len(demand) = len(allocation) = len(refused) = n`.
2. `hash` equals the hash recomputed from the other fields.
3. `tick` is the previous tick plus 1.
4. `prev` equals the previous hash (`G` for the first).
5. Every demand value is finite.
6. Every allocation satisfies `floor[r] <= a <= cap[r]`.
7. Applying the rule to the previous state and this demand gives exactly
   (bit for bit) this `allocation`, `refused`, `reallocated`,
   `refusals_total` and `reallocations_total`.

After the last certificate, the chain head `(tick, hash)` must equal
`(T, A)`. An unanchored chain is only shown to be *consistent*.

## Text log

UTF-8 lines. Blank lines and lines starting with `#` are ignored. The
first other line is the configuration:

```
config=3 caps=C0,C1,... floors=F0,F1,... deadband=D
```

Every following line is a certificate, fields in this order, separated by
one space:

```
t=TICK prev=HEX64 d=D0,D1,... a=A0,A1,... r=BITS R=0|1 nr=TOTAL nR=TOTAL h=HEX64
```

`BITS` is one `0`/`1` per resource. Reals are decimal strings that parse
to exactly the encoded binary64 value (this crate writes the shortest
such string, for example `1.0`, `0.25`, `-0.0`, `1e300`). Hex digits may
be upper or lower case on input and are written lower case.
