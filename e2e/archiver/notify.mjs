export async function sendArchiveNotification({ suiteName, runLabel, passed, failed, skipped, drivePath }) {
  const webhookUrl = process.env.E2E_NOTIFY_WEBHOOK_URL || "";
  const summaryLine = `[DayNote E2E] ${suiteName} (${runLabel}): ${passed} passed, ${failed} failed, ${skipped} skipped${drivePath ? ` | Drive: ${drivePath}` : ""}`;

  if (!webhookUrl) {
    console.log(summaryLine);
    return { sent: false, reason: "webhook-not-configured" };
  }

  const resp = await fetch(webhookUrl, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      text: summaryLine,
      suiteName,
      runLabel,
      passed,
      failed,
      skipped,
      drivePath: drivePath || null,
    }),
  });
  return { sent: resp.ok, status: resp.status };
}
