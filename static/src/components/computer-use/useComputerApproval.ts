import { computed, ref } from 'vue';
import { useComputerStore } from '@/stores/computerUse';

type Scope = { workspace?: string | null; conversation?: string | null };
type Request = NonNullable<ReturnType<typeof useComputerStore>['info']['approval']>;
export type ApplicationPrompt = Request & { deciding: boolean };
export type ApplicationDecision = { id: string; choice: 0 | 1 | 2 };

// The desktop owns this request. Keep presentation state local to its composer
// and never insert it into the task approval queue or its review history.
export function useComputerApproval(scope: () => Scope | null) {
  const computer = useComputerStore();
  const collapsedId = ref('');
  const decidingId = ref('');
  const application = computed<ApplicationPrompt | null>(() => {
    const current = scope();
    const request = computer.info.approval;
    if (
      !current?.conversation ||
      !computer.available ||
      !computer.info.enabled ||
      current.workspace !== computer.workspace ||
      current.conversation !== computer.conversation ||
      !request?.id
    )
      return null;
    return { ...request, deciding: decidingId.value === request.id };
  });
  const collapsed = computed(
    () => !!application.value && collapsedId.value === application.value.id
  );

  function collapse() {
    collapsedId.value = application.value?.id || '';
  }
  function restore() {
    collapsedId.value = '';
  }
  async function decide({ id, choice }: ApplicationDecision) {
    const current = application.value;
    if (!current || current.id !== id || current.deciding || collapsed.value) return;
    decidingId.value = id;
    try {
      await computer.act('decide', { id, choice });
    } finally {
      if (decidingId.value === id) decidingId.value = '';
    }
  }
  return { application, collapsed, collapse, restore, decide };
}
