# Диагностика голосовых ответов / Voice diagnostics

[Руководство пользователя](USER-GUIDE.ru.md) · [Voice modes](YA-JARVIS-0119.md#english)

Если агент завершил задачу, но колонка молчит, не повторяйте саму задачу. Сначала проверьте доставку и сохранённый результат.

## Быстрая проверка

1. В карточке OpenClaw Async проверьте **Статус задач** и **Проверить подключение и агентов**.
2. В **Дополнительных действиях** запустите **Проверить звуковое уведомление**. Это фиксированная голосовая фраза без запроса в OpenClaw. Успех подтверждает этот способ озвучки, но фраза может быть взята из кэша и не проверяет новый диалог.
3. Проверьте настройки уведомления, DND/тишину, активный разговор, разрешение **Начинать голосовой диалог**. После установки ZIP из файла разрешение нужно включить заново.
4. В логах YaJarvis (источник Джарвис) отфильтруйте `openclaw-async`, а для ошибок синтеза также `Синтез отклика`.

| Событие | Что означает |
|---|---|
| `agent: Отправка задачи (одна попытка)` | Начата отправка новой задачи. |
| `agent: Приём подтверждён Gateway` | Gateway подтвердил приём, но задача может ещё выполняться. |
| `agent.wait: Получен конечный статус и текст результата` | Итог сохранён в журнале. |
| `deferred: Ядро приняло результат в исходный диалог` | Принят `dialog.complete`, но не обязательно озвучен. |
| `notify/announce: YaJarvis подтвердил окончание озвучки` | Ядро подтвердило завершение объявления. Человек мог его не услышать. |
| `notify/start: Ядро приняло запрос нового диалога` | Ядро приняло `dialog.start`, но вступление ещё может не прозвучать. |
| `result: Сохранённое состояние задачи прочитано` | Чтение существующего результата, без запуска новой задачи. |

## Типовые ситуации

- **Нет отдельного уведомления:** если результат был передан в исходный разговор, отдельный дубль не нужен. Если активен другой диалог, плагин ждёт освобождения; если включена тишина, ядро может пропустить уведомление. Пропущенные или неоднозначные уведомления автоматически не повторяются.
- **Новый диалог не разрешён:** проверьте отдельный переключатель в карточке плагина. Ядро может отклонить запуск также из-за выбранного профиля, занятой колонки, отключённого микрофона или DND.
- **`Синтез отклика: тайм-аут генерации` / `не удалось озвучить первую реплику`:** ядро приняло запрос, но не смогло сгенерировать открывающую фразу. Эта ситуация периодически наблюдалась в YaJarvis 0.11.9. Проверка обычного объявления может при этом успешно работать (другой путь синтеза и возможный кэш). Используйте «Голосовое уведомление» как альтернативу. Причина тайм-аутов не доказана.
- **Джарвис повторно задаёт вопрос агенту:** попросите явно «Прочитай сохранённый результат OpenClaw от [агент], не запускай новую задачу». В логе должен быть `openclaw_result`, не `ask_openclaw`. Проверьте [промпт GPT-Live](GPT-LIVE-PROMPT-ASYNC.md). Модель может ошибиться при выборе инструмента; не подтверждайте новое действие, если нужен только результат.

## English quick checklist

- Check task status and Gateway connection in the plugin panel. Test speech under maintenance actions (no Gateway task is sent). A cached test phrase is not proof of fresh synthesis or successful new-dialogue opening.
- Verify separate notification settings, DND/quiet hours, active dialogue and the proactive-dialogue grant, which is reset by file ZIP updates.
- Filter YaJarvis logs for `openclaw-async`. Gateway ACK means accepted work; `agent.wait` terminal means completion observed; deferred/start ACK means the core accepted delivery, not necessarily playback. `notify/announce` completion is the core's playback acknowledgment. `result` means local saved-result retrieval.
- If first-phrase generation times out, select Voice announcement and ask explicitly for the saved result using `openclaw_result`. Do not repeat the original job. The underlying synthesis failure has not been conclusively explained.

See [test evidence](TESTING.md), [architecture](ARCHITECTURE.md) and [YaJarvis 0.11.9 opening implementation](https://github.com/newfpv/YaJarvis/blob/8b73efa8e00d880c8a5ad6a40cc7f314187fcc05/jarvis/core/src/engine.rs#L5177-L5196). Logs from the core can contain excerpts of your requests and answers; sanitize them before sharing.
