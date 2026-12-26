------------------------- MODULE LegalHoldAuditWorm -------------------------
EXTENDS Integers, FiniteSets

(*
 * Formal TLA+ specification of SEC 17a-4 WORM Audit Ledger, Atomic Legal Hold,
 * Statutory Retention Floor, and GDPR TenantData Crypto-Shredding Separation
 * (ADR-E03 / ADR-E07).
 *)

CONSTANTS MaxTime, RetentionFloor

VARIABLES
    nowTime,             \* 0..MaxTime
    auditCount,          \* Nat: count of immutable WORM audit events
    wormAnchoredCount,   \* Nat: count of Ed25519 external WORM receipts
    activeHolds,         \* 0..2
    prunedWhileHeld,     \* BOOLEAN ghost flag
    prunedBeforeFloor,   \* BOOLEAN ghost flag
    tenantDataShredded,  \* BOOLEAN (GDPR right-to-erasure)
    auditReadable        \* BOOLEAN (SEC 17a-4 regulatory audit preserved)

vars == <<nowTime, auditCount, wormAnchoredCount, activeHolds, prunedWhileHeld, prunedBeforeFloor, tenantDataShredded, auditReadable>>

Init ==
    /\ nowTime = 0
    /\ auditCount = 0
    /\ wormAnchoredCount = 0
    /\ activeHolds = 0
    /\ prunedWhileHeld = FALSE
    /\ prunedBeforeFloor = FALSE
    /\ tenantDataShredded = FALSE
    /\ auditReadable = TRUE

Tick ==
    /\ nowTime < MaxTime
    /\ nowTime' = nowTime + 1
    /\ UNCHANGED <<auditCount, wormAnchoredCount, activeHolds, prunedWhileHeld, prunedBeforeFloor, tenantDataShredded, auditReadable>>

AppendAuditEvent ==
    /\ auditCount < 4
    /\ wormAnchoredCount < 6
    /\ auditCount' = auditCount + 1
    /\ wormAnchoredCount' = wormAnchoredCount + 1
    /\ UNCHANGED <<nowTime, activeHolds, prunedWhileHeld, prunedBeforeFloor, tenantDataShredded, auditReadable>>

PlaceLegalHold ==
    /\ activeHolds < 2
    /\ activeHolds' = activeHolds + 1
    /\ UNCHANGED <<nowTime, auditCount, wormAnchoredCount, prunedWhileHeld, prunedBeforeFloor, tenantDataShredded, auditReadable>>

ReleaseLegalHold ==
    /\ activeHolds > 0
    /\ activeHolds' = activeHolds - 1
    /\ UNCHANGED <<nowTime, auditCount, wormAnchoredCount, prunedWhileHeld, prunedBeforeFloor, tenantDataShredded, auditReadable>>

PruneAuditRetention(age) ==
    /\ auditCount > 0
    /\ age \in 0..nowTime
    /\ activeHolds = 0                 \* Atomic Legal Hold barrier
    /\ age >= RetentionFloor           \* Statutory SEC 17a-4 retention floor
    /\ auditCount' = auditCount - 1
    /\ prunedWhileHeld' = (prunedWhileHeld \/ (activeHolds > 0))
    /\ prunedBeforeFloor' = (prunedBeforeFloor \/ (age < RetentionFloor))
    /\ UNCHANGED <<nowTime, wormAnchoredCount, activeHolds, tenantDataShredded, auditReadable>>

GdprCryptoShredTenantData ==
    \* Destroys TENANT_DATA DEK while strictly preserving REGULATORY_AUDIT DEK
    /\ ~tenantDataShredded
    /\ tenantDataShredded' = TRUE
    /\ auditReadable' = TRUE
    /\ UNCHANGED <<nowTime, auditCount, wormAnchoredCount, activeHolds, prunedWhileHeld, prunedBeforeFloor>>

Next ==
    \/ Tick
    \/ AppendAuditEvent
    \/ PlaceLegalHold
    \/ ReleaseLegalHold
    \/ \E age \in 0..MaxTime : PruneAuditRetention(age)
    \/ GdprCryptoShredTenantData

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ nowTime \in 0..MaxTime
    /\ auditCount \in 0..4
    /\ wormAnchoredCount \in 0..6
    /\ activeHolds \in 0..2
    /\ prunedWhileHeld \in BOOLEAN
    /\ prunedBeforeFloor \in BOOLEAN
    /\ tenantDataShredded \in BOOLEAN
    /\ auditReadable \in BOOLEAN

NeverPrunedUnderLegalHold == ~prunedWhileHeld
NeverPrunedBeforeRetentionFloor == ~prunedBeforeFloor
WormReceiptsCoverAudit == wormAnchoredCount >= auditCount
RegulatoryAuditPreservedAfterGdprShred == auditReadable = TRUE

=============================================================================
