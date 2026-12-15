/** 未消费的响应可能让 Chromium 一直持有共享内存。仅用于确定不再读正文的分支。 */
export async function discardResponseBody(response: Response): Promise<void> {
  try {
    await response.body?.cancel();
  } catch {
    // 请求可能已被中止。释放失败不应改变 HTTP 结果或覆盖原始错误。
  }
}
