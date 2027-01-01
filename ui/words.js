// Очередь слов для островка. Распознанное приходит порциями примерно раз в 0,3 с:
// порция расходится по одному слову до прихода следующей, а одиночное слово видно сразу.
export const pause = left => left ? Math.max(80, 200 / left) : 80
export const KEEP = 4 // сильно отстали: показываем только последние слова

export function queue(show, later = setTimeout, drop = clearTimeout) {
  let heard = [], shown = 0, next = 0
  function pump() {
    next = 0
    if (shown >= heard.length) return
    if (heard.length - shown > KEEP) shown = heard.length - KEEP
    show(heard[shown++], shown - 1)
    next = later(pump, pause(heard.length - shown))
  }
  return {
    reset() { drop(next); heard = []; shown = next = 0 },
    push(text) {
      heard = text ? text.split(/\s+/) : []
      if (heard.length && shown >= heard.length) {
        // последнее слово уточнилось: меняем на месте
        shown = heard.length
        show(heard[shown - 1], shown - 1)
      }
      if (!next) pump()
    },
  }
}
