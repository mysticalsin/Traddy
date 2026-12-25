//+------------------------------------------------------------------+
//| TraddyReadOnlyExporter.mq5                                       |
//| Neon Swarm V8 — Strictly READ-ONLY MetaTrader 5 Account Exporter |
//| SAFETY: ZERO OrderSend / CTrade / PositionOpen / Close calls.    |
//+------------------------------------------------------------------+
#property strict
#property indicator_chart_window
#property indicator_plots 0

input int    ExportIntervalSeconds = 5;
input string OutputFileName        = "traddy_mt5_readonly_snapshot.json";

int OnInit() {
   EventSetTimer(MathMax(ExportIntervalSeconds, 2));
   return(INIT_SUCCEEDED);
}

void OnDeinit(const int reason) {
   EventKillTimer();
}

int OnCalculate(const int rates_total,
                const int prev_calculated,
                const datetime &time[],
                const double &open[],
                const double &high[],
                const double &low[],
                const double &close[],
                const long &tick_volume[],
                const long &volume[],
                const int &spread[]) {
   return(rates_total);
}

void OnTimer() {
   int handle = FileOpen(OutputFileName, FILE_WRITE|FILE_TXT|FILE_ANSI);
   if (handle == INVALID_HANDLE) return;

   long tradeMode = AccountInfoInteger(ACCOUNT_TRADE_MODE);
   string acctType = (tradeMode == ACCOUNT_TRADE_MODE_DEMO) ? "BROKER_DEMO" : "LIVE_READ_ONLY";
   string currency = AccountInfoString(ACCOUNT_CURRENCY);
   double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
   double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
   double balance = AccountInfoDouble(ACCOUNT_BALANCE);
   double equity  = AccountInfoDouble(ACCOUNT_EQUITY);
   int openPositions = PositionsTotal();
   int pendingOrders = OrdersTotal();

   string json = StringFormat(
      "{\"adapter\":\"mt5-mql5-readonly\",\"timestamp_utc\":%I64d,\"account_type\":\"%s\",\"currency\":\"%s\",\"symbol\":\"%s\",\"bid\":%.5f,\"ask\":%.5f,\"balance\":%.2f,\"equity\":%.2f,\"open_orders\":%d,\"read_only\":true}",
      (long)TimeGMT(), acctType, currency, _Symbol, bid, ask, balance, equity, openPositions + pendingOrders
   );
   FileWriteString(handle, json);
   FileClose(handle);
}
