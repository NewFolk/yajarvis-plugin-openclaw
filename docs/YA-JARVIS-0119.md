# Голосовые режимы YaJarvis 0.11.9 / Voice modes

[Руководство пользователя](USER-GUIDE.ru.md) · [English](#english) · [Промпт](GPT-LIVE-PROMPT-ASYNC.md)

## Как выбрать режим

Для обычного использования рекомендуется **OpenClaw как инструмент GPT-Live**. Джарвис ведёт разговор сам, а при необходимости отправляет задачу агенту через `ask_openclaw`. Никакие дополнительные STT/TTS и серверы не нужны.

| | Инструмент (рекомендуемый) | Текстовый бэкенд (экспериментальный) |
|---|---|---|
| Кто ведёт обычный диалог | GPT-Live | GPT-Live |
| Как запрос попадает в OpenClaw | Function Calling | GPT-Live по подписке делегирует текстовый вопрос выбранному обработчику |
| Синхронное ожидание | 0–5 с | 0–20 с |
| Результат после окна ожидания | Нативный отложенный результат при наличии действительного билета; иначе отдельное уведомление/журнал | Статус задачи, далее отдельное уведомление/журнал |
| Настройка | Обычный GPT-Live + [промпт инструмента](GPT-LIVE-PROMPT-ASYNC.md#режим-инструмента) | Отдельный профиль и [промпт бэкенда](GPT-LIVE-PROMPT-ASYNC.md#режим-текстового-бэкенда) |

## Возвращение результата в текущий разговор

Настройка **Голос и время ожидания → Возвращать результат в текущий разговор** включена по умолчанию. При наличии `continuation` в вызове инструмента, после быстрого окна ожидания плагин сохраняет билет в RAM и может вернуть завершённую задачу через `dialog.complete`.

```text
Вы: «Джарвис, попроси Codex проверить проект»
     → ask_openclaw → задача принята Gateway
     → агент работает в фоне
     → dialog.complete → GPT-Live получает настоящий ответ агента
Джарвис: естественно озвучивает результат; можно продолжить диалог
```

Это не гарантирует, что задача всегда успеет вернуться в исходный разговор. Ядро YaJarvis выдаёт билет на 45 с для нативного Live и до 120 с для Classic / подписки с делегированием. Плагин оставляет резерв 1 с / 26 с соответственно (включая рендеринг ядра до 25 с для последнего пути). `accepted=true` подтверждает приём результата ядром, не воспроизведение. Если диалог закрыт до отправки, билет истёк или однозначно отклонён как `stale_ticket`, применяется отдельное уведомление. При принятом callback с неизвестным результатом озвучки повторной попытки нет. Длительная задача продолжает выполняться вне зависимости от билета; сохранённый результат можно прочитать позже.

## Уведомления: содержание и способ доставки

| Содержание | Голосовое уведомление (по умолчанию) | Начать новый диалог (экспериментально) |
|---|---|---|
| Сообщить о готовности | «Ответ агента готов». | Вопрос «Хотите узнать результат?». |
| Прочитать начало ответа | Фрагмент текста до 500 символов. | Короткий фактический фрагмент, затем для длинного ответа «Продолжить?». |
| Не уведомлять | Отдельное уведомление отключено. | Отдельное уведомление отключено. |

**Голосовое уведомление** (`dialog.announce`): ядро сообщает об окончании озвучки; учитывает DND и тишину. `true` не означает, что человек точно услышал. Пропущенная и неоднозначная доставка не повторяются автоматически. Для особых случаев имеется прежний `say` («Простая озвучка»), который не подтверждает воспроизведение.

**Начать новый диалог** (`dialog.start`): в карточке плагина включите отдельное разрешение **Начинать голосовой диалог**. После загрузки каждого ZIP из файла повторно подтвердите разрешение — это защита ядра. Джарвис озвучивает вступительную реплику, затем слушает без слова активации. Если первая фраза не произнеслась, микрофон для ответа не откроется. В режиме «Прочитать начало ответа» всё вступление ограничено 180 символами, потому что ядро ограничивает синтез 20 секундами; длительность не гарантируется. Если ответ длинный, после фрагмента можно сказать «Да, продолжай». `openclaw_result` получает именно объявленную задачу при активном фокусе и совпадающем агенте; если известен точный ID, он имеет приоритет. Фокус находится в RAM и сбрасывается в конце диалога (дополнительный лимит 120 с). Новый диалог не восстанавливает историю прежней Live-сессии.

Известное ограничение: на 0.11.9 в ходе проверок несколько раз наблюдался тайм-аут первой фразы при принятом `dialog.start`; в другом тесте новый диалог и чтение сохранённого результата успешно сработали. Первопричина сбоя не установлена. При однозначном отказе `permission_denied` / `unsupported_profile` предусмотрен переход на обычное уведомление. При неизвестном исходе запуска плагин не повторяет его и не запускает агентскую задачу заново. Надёжный альтернативный сценарий — **Голосовое уведомление** и запрос сохранённого результата.

Дополнительные тихие часы применяются только к `dialog.announce` и заменяют стандартное ночное окно. Для `dialog.start` используйте «Не беспокоить» колонки. Не включайте чтение результатов в общей комнате, если они содержат конфиденциальную информацию.

## OpenClaw как текстовый бэкенд GPT-Live по подписке

Это **необязательная экспериментальная функция**. Она не превращает OpenClaw в голосовую модель: GPT-Live остаётся голосовым интерфейсом.

1. Создайте отдельный профиль ассистента, чтобы не изменять основной.
2. В нём выберите **GPT-Live по подписке → Кому GPT-Live передаёт вопросы → OpenClaw Async** (механизм [PR #448](https://github.com/newfpv/YaJarvis/pull/448)).
3. В настройках плагина разверните **OpenClaw как текстовый бэкенд GPT-Live**. Выберите агента бэкенда из разрешённых; если не указан — агент по умолчанию. Окно ответа 15 с по умолчанию, максимум 20 с.
4. Добавьте [промпт режима бэкенда](GPT-LIVE-PROMPT-ASYNC.md#режим-текстового-бэкенда) в отдельный профиль. Попробуйте read-only вопрос и уточнение. Для конкретного агента модель может делегировать `agent:<id>` на первой строке и текст задачи на второй; для чтения `openclaw_result [agent_id|task_uuid]`. Это соглашения нашего плагина, не отдельные команды Gateway.

Ядро даёт `llm.chat` 30 с; плагин оставляет запас и ждёт до 20 с. Сюда не предоставляется билет `dialog.complete`. Если OpenClaw работает дольше, итог остаётся в журнале, будет доступен через отдельное уведомление и чтение. В OpenClaw отправляется одна текущая задача без всей истории YaJarvis, системных инструкций и схем инструментов. Память поддерживается в сессии агента, если выбрана постоянная сессия. Доступность делегирования зависит от голосового провайдера и промпта. Этот режим проверен автоматическими тестами, но не подтверждён на реальной колонке.

## English

### Tool mode versus text backend

**Recommended:** keep your usual GPT-Live profile and the [tool-mode prompt](GPT-LIVE-PROMPT-ASYNC.md#tool-mode-english). GPT-Live handles ordinary conversation and delegates tasks via `ask_openclaw`. The plugin waits up to 5 s; when the core provides a continuation ticket, a slower result may return to the original dialogue through `dialog.complete`. The native ticket lasts 45 s; Classic/subscription delegation can provide up to 120 s. The plugin reserves 1 s / 26 s respectively for RPC and core processing. Accepted delivery is not proof of playback. An expired ticket, dialogue closed before dispatch, or definite `stale_ticket` allows separate notification; an accepted or ambiguous callback is not replayed. Long tasks keep running even when the ticket expires.

**Optional experimental text backend:** create a separate GPT-Live **subscription** profile, select OpenClaw Async as its question handler (see [PR #448](https://github.com/newfpv/YaJarvis/pull/448)), configure an allowed backend agent and the response window (default 15 s, maximum 20 s), and use the [backend-mode prompt](GPT-LIVE-PROMPT-ASYNC.md#text-backend-mode-english-experimental). The core's `llm.chat` limit is 30 s; it has no deferred tool ticket. Only the current delegated text is sent; not full conversation history, tools or system instructions. For routing the plugin understands `agent:<id>` on the first line and the request on the next; explicit read-only retrieval is `openclaw_result [agent_id|task_uuid]`. These are plugin conventions, not Gateway APIs. Backend routing is automated-test covered but not physically accepted.

### Notification content and delivery

| Content | Voice announcement (default) | Start a new dialogue (experimental) |
|---|---|---|
| Readiness only | Announces that an answer is ready. | Asks whether you want the answer. |
| Answer excerpt | Reads the first 500 characters of the answer. | Reads a short actual excerpt and asks whether to continue if needed. |
| Off | No separate notification. | No separate notification. |

`dialog.announce` waits for playback completion and respects quiet/DND restrictions; it is not proof that the listener heard the audio. The compatibility `say` mode has no playback ACK. `dialog.start` requires the owner's separate proactive-dialogue grant, reset after each file ZIP update. A new dialogue is **not** a resumption of the original Live session. Its opening is bounded to 180 characters for excerpts, taking account of the core's 20 s synthesis limit. After the opening, speak without a wake word. The announced job is pinned briefly in RAM and cleared at dialogue end; `openclaw_result` with no task ID (including empty or null) reads the matching pinned job, otherwise the latest matching task. Explicit IDs take priority. Definite permission / unsupported-profile refusals may fall back to an announcement, but ambiguous starts are not retried. Intermittent first-phrase synthesis timeouts have been observed on 0.11.9; successful readiness dialogue and saved-result retrieval are recorded in [test evidence](TESTING.md). Use voice announcements as the fallback and request saved results manually. Summary opening requires hardware acceptance. Custom quiet hours apply only to announcements; use speaker DND for new dialogues. Shared rooms should use readiness-only if the result may contain private data.

## Источники / Source contracts

Verified YaJarvis [0.11.9 source revision](https://github.com/newfpv/YaJarvis/tree/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05), [plugin API](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/docs/PLUGIN-AGENT.md), [deferred tool results](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/docs/DIALOG-COMPLETE.md). See [architecture](ARCHITECTURE.md) and [test evidence](TESTING.md) for precise implementation and measured observations.
