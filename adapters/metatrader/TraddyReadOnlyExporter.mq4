//+------------------------------------------------------------------+
//| TraddyReadOnlyExporter.mq4                                       |
//| Neon Swarm V8 — Strictly READ-ONLY MetaTrader 4 Account Exporter |
//| SAFETY: ZERO OrderSend / OrderModify / OrderClose calls exist.   |
//+------------------------------------------------------------------+
#property strict
#property indicator_chart_window

input int ExportIntervalSeconds = 5;
input string OutputFileName = "traddy_mt4_readonly_snapshot.json";

int OnInit() {
   EventSetTimer(MathMax(ExportIntervalSeconds, 2));
   return(INIT_SUCCEEDED);
}

void OnDeinit(const int reason) {
   EventKillTimer();
}

int OnCalculate(const int rates_total, const int prev_calculated,
                const datetime &time[], const double &open[], const double &high[],
                const double &low[], const double &close[], const long &tick_volume[],
                const long &volume[], const int &spread[]) {
   return(rates_total);
}

void OnTimer() {
   int handle = FileOpen(OutputFileName, FILE_WRITE|FILE_TXT|FILE_ANSI);
   if (handle == INVALID_HANDLE) return;

   string acctType = IsDemo() ? "BROKER_DEMO" : "LIVE_READ_ONLY";
   string json = StringFormat(
      "{\"adapter\":\"mt4-mql4-readonly\",\"timestamp_utc\":%d,\"account_type\":\"%s\",\"currency\":\"%s\",\"symbol\":\"%s\",\"bid\":%.5f,\"ask\":%.5f,\"balance\":%.2f,\"equity\":%.2f,\"open_orders\":%d,\"read_only\":true}",
      (int)TimeGMT(), acctType, AccountCurrency(), Symbol(), Bid, Ask, AccountBalance(), AccountEquity(), OrdersTotal()
   );
   FileWriteString(handle, json);
   FileClose(handle);
}
