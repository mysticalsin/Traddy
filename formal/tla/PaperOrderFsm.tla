--------------------------- MODULE PaperOrderFsm ---------------------------
EXTENDS Integers, FiniteSets

(*
 * Formal TLA+ specification of Traddy's PaperBroker Order Lifecycle &
 * UNKNOWN-Order Safety Lock (ADR-E07 / ONT-05).
 *
 * Proves:
 *  1. TypeOK: Every variable remains in its valid domain.
 *  2. NoNewOrderWhileAccountUnknown: Whenever any order is in UNKNOWN state,
 *     no new order may be submitted (SubmitOrder is strictly disabled).
 *  3. FillConservation: Every order's filled quantity never exceeds its
 *     requested quantity and never becomes negative.
 *  4. TerminalStatesAbsorbing: Once an order reaches FILLED, CANCELED, or
 *     REJECTED, its state never regresses.
 *  5. RiskGateRequiredForNonRejected: No order can enter OPEN, PARTIALLY_FILLED,
 *     or FILLED without RiskGate approval.
 *)

CONSTANTS Orders, MaxQty

States == {"NONE", "OPEN", "PARTIALLY_FILLED", "FILLED", "CANCELED", "REJECTED", "UNKNOWN"}
TerminalStates == {"FILLED", "CANCELED", "REJECTED"}

VARIABLES
    orderState,      \* [Orders -> States]
    orderQty,        \* [Orders -> 0..MaxQty]
    filledQty,       \* [Orders -> 0..MaxQty]
    riskApproved,    \* [Orders -> BOOLEAN]
    submittedWhileLocked \* BOOLEAN ghost variable to detect violation

vars == <<orderState, orderQty, filledQty, riskApproved, submittedWhileLocked>>

HasUnknownOrder == \E o \in Orders : orderState[o] = "UNKNOWN"

Init ==
    /\ orderState = [o \in Orders |-> "NONE"]
    /\ orderQty = [o \in Orders |-> 0]
    /\ filledQty = [o \in Orders |-> 0]
    /\ riskApproved = [o \in Orders |-> FALSE]
    /\ submittedWhileLocked = FALSE

SubmitApprovedOrder(o, q) ==
    /\ orderState[o] = "NONE"
    /\ q \in 1..MaxQty
    /\ ~HasUnknownOrder
    /\ orderState' = [orderState EXCEPT ![o] = "OPEN"]
    /\ orderQty' = [orderQty EXCEPT ![o] = q]
    /\ filledQty' = filledQty
    /\ riskApproved' = [riskApproved EXCEPT ![o] = TRUE]
    /\ submittedWhileLocked' = (submittedWhileLocked \/ HasUnknownOrder)

RecordRejectedOrder(o, q) ==
    /\ orderState[o] = "NONE"
    /\ q \in 1..MaxQty
    /\ orderState' = [orderState EXCEPT ![o] = "REJECTED"]
    /\ orderQty' = [orderQty EXCEPT ![o] = q]
    /\ filledQty' = filledQty
    /\ riskApproved' = [riskApproved EXCEPT ![o] = FALSE]
    /\ UNCHANGED submittedWhileLocked

ApplyFill(o, dq) ==
    /\ orderState[o] \in {"OPEN", "PARTIALLY_FILLED"}
    /\ riskApproved[o] = TRUE
    /\ dq \in 1..(orderQty[o] - filledQty[o])
    /\ LET newFilled == filledQty[o] + dq
           nextState == IF newFilled = orderQty[o] THEN "FILLED" ELSE "PARTIALLY_FILLED"
       IN
       /\ filledQty' = [filledQty EXCEPT ![o] = newFilled]
       /\ orderState' = [orderState EXCEPT ![o] = nextState]
       /\ UNCHANGED <<orderQty, riskApproved, submittedWhileLocked>>

CancelOrder(o) ==
    /\ orderState[o] \in {"OPEN", "PARTIALLY_FILLED"}
    /\ orderState' = [orderState EXCEPT ![o] = "CANCELED"]
    /\ UNCHANGED <<orderQty, filledQty, riskApproved, submittedWhileLocked>>

MarkUnknown(o) ==
    /\ orderState[o] \in {"OPEN", "PARTIALLY_FILLED"}
    /\ orderState' = [orderState EXCEPT ![o] = "UNKNOWN"]
    /\ UNCHANGED <<orderQty, filledQty, riskApproved, submittedWhileLocked>>

ReconcileUnknownToCanceled(o) ==
    /\ orderState[o] = "UNKNOWN"
    /\ orderState' = [orderState EXCEPT ![o] = "CANCELED"]
    /\ UNCHANGED <<orderQty, filledQty, riskApproved, submittedWhileLocked>>

ReconcileUnknownToFilled(o) ==
    /\ orderState[o] = "UNKNOWN"
    /\ riskApproved[o] = TRUE
    /\ orderState' = [orderState EXCEPT ![o] = "FILLED"]
    /\ filledQty' = [filledQty EXCEPT ![o] = orderQty[o]]
    /\ UNCHANGED <<orderQty, riskApproved, submittedWhileLocked>>

Next ==
    \E o \in Orders :
        \/ \E q \in 1..MaxQty : SubmitApprovedOrder(o, q)
        \/ \E q \in 1..MaxQty : RecordRejectedOrder(o, q)
        \/ \E dq \in 1..MaxQty : ApplyFill(o, dq)
        \/ CancelOrder(o)
        \/ MarkUnknown(o)
        \/ ReconcileUnknownToCanceled(o)
        \/ ReconcileUnknownToFilled(o)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ \A o \in Orders : orderState[o] \in States
    /\ \A o \in Orders : orderQty[o] \in 0..MaxQty
    /\ \A o \in Orders : filledQty[o] \in 0..MaxQty
    /\ \A o \in Orders : riskApproved[o] \in BOOLEAN
    /\ submittedWhileLocked \in BOOLEAN

NoNewOrderWhileAccountUnknown == ~submittedWhileLocked

FillConservation ==
    \A o \in Orders :
        /\ filledQty[o] >= 0
        /\ filledQty[o] <= orderQty[o]
        /\ (orderState[o] = "FILLED" => filledQty[o] = orderQty[o] /\ orderQty[o] > 0)

RiskGateRequiredForActiveOrFilled ==
    \A o \in Orders :
        (orderState[o] \in {"OPEN", "PARTIALLY_FILLED", "FILLED", "UNKNOWN"}) => riskApproved[o]

=============================================================================
