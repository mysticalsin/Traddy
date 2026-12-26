--------------------------- MODULE TenantIsolation ---------------------------
EXTENDS Integers, FiniteSets

(*
 * Formal TLA+ specification of Traddy's Multi-Tenant RequestContext,
 * Envelope KMS AAD Binding, Live Credential Revocation & Mid-Session WS Kick
 * (ADR-E02 / ADR-E03 / ADR-E04).
 *)

CONSTANTS Tenants, Tokens

VARIABLES
    tokenTenant,     \* [Tokens -> Tenants]
    tokenRevoked,    \* [Tokens -> BOOLEAN]
    wsConnected,     \* [Tokens -> BOOLEAN]
    wsTenant,        \* [Tokens -> Tenants \cup {""}]
    revocationEpoch, \* 0..3
    wsSeenEpoch,     \* [Tokens -> 0..3]
    crossTenantRead, \* BOOLEAN ghost flag
    revokedServed    \* BOOLEAN ghost flag

vars == <<tokenTenant, tokenRevoked, wsConnected, wsTenant, revocationEpoch, wsSeenEpoch, crossTenantRead, revokedServed>>

Init ==
    /\ tokenTenant = [t \in Tokens |-> IF t = "tok_a" THEN "alpha" ELSE "beta"]
    /\ tokenRevoked = [t \in Tokens |-> FALSE]
    /\ wsConnected = [t \in Tokens |-> FALSE]
    /\ wsTenant = [t \in Tokens |-> ""]
    /\ revocationEpoch = 0
    /\ wsSeenEpoch = [t \in Tokens |-> 0]
    /\ crossTenantRead = FALSE
    /\ revokedServed = FALSE

HttpRequest(tok, targetTenant) ==
    /\ tok \in Tokens
    /\ targetTenant \in Tenants
    /\ ~tokenRevoked[tok]                     \* Live revocation gate
    /\ tokenTenant[tok] = targetTenant        \* Server-derived TenantId isolation
    /\ crossTenantRead' = (crossTenantRead \/ (tokenTenant[tok] # targetTenant))
    /\ revokedServed' = (revokedServed \/ tokenRevoked[tok])
    /\ UNCHANGED <<tokenTenant, tokenRevoked, wsConnected, wsTenant, revocationEpoch, wsSeenEpoch>>

OpenWsSession(tok) ==
    /\ tok \in Tokens
    /\ ~tokenRevoked[tok]
    /\ ~wsConnected[tok]
    /\ wsConnected' = [wsConnected EXCEPT ![tok] = TRUE]
    /\ wsTenant' = [wsTenant EXCEPT ![tok] = tokenTenant[tok]]
    /\ wsSeenEpoch' = [wsSeenEpoch EXCEPT ![tok] = revocationEpoch]
    /\ UNCHANGED <<tokenTenant, tokenRevoked, revocationEpoch, crossTenantRead, revokedServed>>

RevokeToken(tok) ==
    /\ tok \in Tokens
    /\ ~tokenRevoked[tok]
    /\ revocationEpoch < 3
    /\ tokenRevoked' = [tokenRevoked EXCEPT ![tok] = TRUE]
    /\ revocationEpoch' = revocationEpoch + 1
    /\ UNCHANGED <<tokenTenant, wsConnected, wsTenant, wsSeenEpoch, crossTenantRead, revokedServed>>

DeliverWsEvent(tok, eventTenant) ==
    /\ tok \in Tokens
    /\ eventTenant \in Tenants
    /\ wsConnected[tok]
    /\ IF wsSeenEpoch[tok] # revocationEpoch /\ tokenRevoked[tok]
       THEN \* Mid-session close 4401 kick
            /\ wsConnected' = [wsConnected EXCEPT ![tok] = FALSE]
            /\ wsTenant' = [wsTenant EXCEPT ![tok] = ""]
            /\ wsSeenEpoch' = [wsSeenEpoch EXCEPT ![tok] = revocationEpoch]
            /\ UNCHANGED <<tokenTenant, tokenRevoked, revocationEpoch, crossTenantRead, revokedServed>>
       ELSE
            /\ ~tokenRevoked[tok]
            /\ wsTenant[tok] = eventTenant    \* Tenant-tagged bus filter
            /\ wsSeenEpoch' = [wsSeenEpoch EXCEPT ![tok] = revocationEpoch]
            /\ crossTenantRead' = (crossTenantRead \/ (tokenTenant[tok] # eventTenant))
            /\ revokedServed' = (revokedServed \/ tokenRevoked[tok])
            /\ UNCHANGED <<tokenTenant, tokenRevoked, wsConnected, wsTenant, revocationEpoch>>

Next ==
    \/ \E tok \in Tokens, ten \in Tenants : HttpRequest(tok, ten)
    \/ \E tok \in Tokens : OpenWsSession(tok)
    \/ \E tok \in Tokens : RevokeToken(tok)
    \/ \E tok \in Tokens, ten \in Tenants : DeliverWsEvent(tok, ten)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ \A t \in Tokens : tokenTenant[t] \in Tenants
    /\ \A t \in Tokens : tokenRevoked[t] \in BOOLEAN
    /\ \A t \in Tokens : wsConnected[t] \in BOOLEAN
    /\ revocationEpoch \in 0..3
    /\ crossTenantRead \in BOOLEAN
    /\ revokedServed \in BOOLEAN

ZeroCrossTenantLeakage == ~crossTenantRead
ZeroRevokedTrafficServed == ~revokedServed
WsTenantMatchesToken ==
    \A t \in Tokens : wsConnected[t] => wsTenant[t] = tokenTenant[t]

=============================================================================
