--------------------------- MODULE MakerCheckerSoD ---------------------------
EXTENDS Integers, FiniteSets

(*
 * Formal TLA+ specification of Traddy's Cryptographic Four-Eyes Maker-Checker
 * Separation of Duties (SoD), TOCTOU Payload Hash Binding, Tenant Isolation,
 * and Atomic Single-Use Execution (ADR-E04 / ADR-E07).
 *)

CONSTANTS Principals, Tenants, Hashes

Statuses == {"NONE", "PENDING", "APPROVED", "REJECTED", "EXECUTED"}

VARIABLES
    status,          \* Statuses
    propTenant,      \* Tenants \cup {""}
    maker,           \* Principals \cup {""}
    checker,         \* Principals \cup {""}
    payloadHash,     \* Hashes \cup {""}
    approvedHash,    \* Hashes \cup {""}
    executedHash,    \* Hashes \cup {""}
    execCount,       \* Nat
    resourceVer,     \* Nat
    propResVer       \* Nat

vars == <<status, propTenant, maker, checker, payloadHash, approvedHash, executedHash, execCount, resourceVer, propResVer>>

PrincipalTenant(p) ==
    IF p \in {"alice", "bob"} THEN "alpha" ELSE "beta"

Init ==
    /\ status = "NONE"
    /\ propTenant = ""
    /\ maker = ""
    /\ checker = ""
    /\ payloadHash = ""
    /\ approvedHash = ""
    /\ executedHash = ""
    /\ execCount = 0
    /\ resourceVer = 1
    /\ propResVer = 0

CreateProposal(p, h) ==
    /\ status = "NONE"
    /\ p \in Principals
    /\ h \in Hashes
    /\ status' = "PENDING"
    /\ propTenant' = PrincipalTenant(p)
    /\ maker' = p
    /\ checker' = ""
    /\ payloadHash' = h
    /\ propResVer' = resourceVer
    /\ UNCHANGED <<approvedHash, executedHash, execCount, resourceVer>>

ApproveProposal(p, expectedHash) ==
    /\ status = "PENDING"
    /\ p \in Principals
    /\ expectedHash \in Hashes
    /\ PrincipalTenant(p) = propTenant          \* Strict tenant boundary
    /\ p # maker                                \* Strict Four-Eyes SoD
    /\ expectedHash = payloadHash               \* Strict TOCTOU payload hash binding
    /\ status' = "APPROVED"
    /\ checker' = p
    /\ approvedHash' = expectedHash
    /\ UNCHANGED <<propTenant, maker, payloadHash, executedHash, execCount, resourceVer, propResVer>>

RejectProposal(p) ==
    /\ status = "PENDING"
    /\ p \in Principals
    /\ PrincipalTenant(p) = propTenant
    /\ p # maker
    /\ status' = "REJECTED"
    /\ checker' = p
    /\ UNCHANGED <<propTenant, maker, payloadHash, approvedHash, executedHash, execCount, resourceVer, propResVer>>

ConcurrentResourceMutation ==
    /\ resourceVer < 2
    /\ resourceVer' = resourceVer + 1
    /\ UNCHANGED <<status, propTenant, maker, checker, payloadHash, approvedHash, executedHash, execCount, propResVer>>

ExecuteProposal(p, expectedHash) ==
    /\ status = "APPROVED"
    /\ p \in Principals
    /\ expectedHash \in Hashes
    /\ PrincipalTenant(p) = propTenant
    /\ expectedHash = payloadHash
    /\ propResVer = resourceVer                 \* Optimistic concurrency / TOCTOU version match
    /\ status' = "EXECUTED"
    /\ executedHash' = expectedHash
    /\ execCount' = execCount + 1
    /\ UNCHANGED <<propTenant, maker, checker, payloadHash, approvedHash, resourceVer, propResVer>>

Next ==
    \/ \E p \in Principals, h \in Hashes : CreateProposal(p, h)
    \/ \E p \in Principals, h \in Hashes : ApproveProposal(p, h)
    \/ \E p \in Principals : RejectProposal(p)
    \/ ConcurrentResourceMutation
    \/ \E p \in Principals, h \in Hashes : ExecuteProposal(p, h)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ status \in Statuses
    /\ execCount \in 0..2
    /\ resourceVer \in 1..2

SeparationOfDuties ==
    (status \in {"APPROVED", "EXECUTED"}) => (checker # "" /\ maker # "" /\ checker # maker)

TenantBoundaryPreserved ==
    (status \in {"APPROVED", "REJECTED", "EXECUTED"}) => (PrincipalTenant(maker) = PrincipalTenant(checker))

ToctouHashIntegrity ==
    /\ (status = "APPROVED" => approvedHash = payloadHash)
    /\ (status = "EXECUTED" => approvedHash = payloadHash /\ executedHash = payloadHash)

SingleUseExecution ==
    /\ execCount <= 1
    /\ (status = "EXECUTED" <=> execCount = 1)

=============================================================================
