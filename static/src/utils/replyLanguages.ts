import { t } from '@/locales';

const choices = [
  'zh-Hans',
  'zh-Hant',
  'en',
  'ja',
  'ko',
  'fr',
  'de',
  'es',
  'pt',
  'it',
  'ru',
  'ar',
  'hi',
  'id',
  'vi',
  'th',
  'tr',
  'uk',
  'nl',
  'pl'
];

/** 按 locale 缓存的 DisplayNames；构造失败（老运行时）用 null 记住，避免反复抛错。 */
const displayNamesCache = new Map<string, Intl.DisplayNames | null>();

function displayNamesFor(locale: string): Intl.DisplayNames | null {
  const cached = displayNamesCache.get(locale);
  if (cached !== undefined) return cached;
  let created: Intl.DisplayNames | null = null;
  try {
    created = new Intl.DisplayNames([locale], { type: 'language' });
  } catch {
    created = null;
  }
  displayNamesCache.set(locale, created);
  return created;
}

/**
 * 语言自身的写法（endonym）：把该语言标签自己作为 DisplayNames 的 locale，
 * 于是 ja 得到「日本語」、de 得到「Deutsch」，与当前界面语言无关。
 * 取不到时先用界面语言的名称，再不行退化为语言标签本身。
 */
function endonym(tag: string, uiLocale: string): string {
  for (const locale of [tag, uiLocale]) {
    const names = displayNamesFor(locale);
    if (!names) continue;
    try {
      const label = names.of(tag);
      if (label) return label;
    } catch {
      // 非法标签（后端可能存了规范化失败的旧值），继续回退
    }
  }
  return tag;
}

export function replyLanguageOptions(locale: string, selected: string) {
  const tags = new Set(choices);
  if (selected && selected !== 'auto') tags.add(selected);
  return [
    // 「自动检测」是一条界面文案，跟随当前前端语言
    { value: 'auto', label: t('personalization.replyLanguageAuto') },
    // 其余语言一律用该语言自己的文字书写，不受界面语言影响
    ...Array.from(tags, (value) => ({ value, label: endonym(value, locale) }))
  ];
}
