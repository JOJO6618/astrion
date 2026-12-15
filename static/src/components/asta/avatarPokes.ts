interface AvatarPoke {
  conversation_id: string;
  context_reset_at: number;
  streak_id: string;
  count: number;
}

const STREAK_GAP_MS = 2_000;
const FIRST_NOTICE = 10;

export function createAvatarPokes(send: (poke: AvatarPoke) => Promise<unknown>) {
  let streak: AvatarPoke | undefined;
  let lastPokeAt = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let generation = 0;
  let delivery = Promise.resolve();

  function enqueue(poke: AvatarPoke) {
    const owner = generation;
    delivery = delivery
      .then(async () => {
        if (owner === generation) await send(poke);
      })
      .catch((error) => {
        console.warn('[asta] Could not deliver avatar poke', error);
      });
    return delivery;
  }

  function reset() {
    clearTimeout(timer);
    streak = undefined;
    generation++;
  }

  function finish() {
    clearTimeout(timer);
    if (streak && streak.count > FIRST_NOTICE) void enqueue(streak);
    streak = undefined;
  }

  function record(conversationId: string, contextResetAt: number, now = performance.now()) {
    if (
      streak &&
      (streak.conversation_id !== conversationId || streak.context_reset_at !== contextResetAt)
    ) {
      reset();
    }
    // Background tabs can delay the timer past the first click of the next streak.
    if (streak && now - lastPokeAt > STREAK_GAP_MS) finish();
    streak ??= {
      conversation_id: conversationId,
      context_reset_at: contextResetAt,
      streak_id: crypto.randomUUID(),
      count: 0
    };
    lastPokeAt = now;
    streak.count++;
    if (streak.count === FIRST_NOTICE) return enqueue({ ...streak });
    if (streak.count > FIRST_NOTICE) {
      clearTimeout(timer);
      timer = setTimeout(finish, STREAK_GAP_MS + 1);
    }
  }

  return { record, reset };
}
