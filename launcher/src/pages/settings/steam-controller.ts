import { steamControllerFields } from '../../controls'
import { renderFieldByKey, tx } from '../../render'
import { esc } from '../../ui'

const frontSvg = "<svg class=\"controller\" viewBox=\"0 0 900 510\" role=\"img\" aria-label=\"Лицевая сторона Steam Controller, интерактивная схема\">\n<defs><linearGradient id=\"bodyGrad\" x1=\"0\" y1=\"0\" x2=\"0.2\" y2=\"1\"><stop stop-color=\"#f1f4f5\"/><stop offset=\".55\" stop-color=\"#cbd5db\"/><stop offset=\"1\" stop-color=\"#9baab4\"/></linearGradient><linearGradient id=\"capGrad\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop stop-color=\"#697d8b\"/><stop offset=\"1\" stop-color=\"#263946\"/></linearGradient><linearGradient id=\"buttonGrad\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop stop-color=\"#536b7b\"/><stop offset=\"1\" stop-color=\"#243744\"/></linearGradient></defs>\n<path class=\"shell\" d=\"M146 125 Q170 55 270 54 L630 54 Q730 55 754 125 L828 355 Q850 435 785 455 Q725 474 681 432 L633 406 C620 401 602 390 578 390 H322 C298 390 280 401 267 406 L219 432 Q175 474 115 455 Q50 435 72 355Z\"/>\n<path class=\"shell-hi\" d=\"M151 127Q175 69 271 68H629Q725 69 749 127L817 352Q837 420 780 440Q726 458 690 419L646 394 C628 386 604 374 576 374 H324 C296 374 272 386 254 394 L210 419Q174 458 120 440Q63 420 83 352Z\"/>\n<path class=\"seam\" d=\"M103 340Q230 313 330 332H570Q670 313 797 340\"/>\n<path class=\"seam\" d=\"M190 428C220 404 240 393 260 393C281 371 302 363 324 363H576C598 363 619 371 640 393C660 393 680 404 710 428\"/>\n<path class=\"seam\" d=\"M450 72V348\" opacity=\".3\"/><path class=\"detail\" d=\"M250 104Q260 88 292 88M650 104Q640 88 608 88\"/>\n<!-- Grip panels: visual rubber zones + separate input hit areas -->\n<g class=\"control\" data-control=\"grip-left\" data-name=\"Левая рукоятка / Grip\" data-kind=\"grip\" tabindex=\"0\" role=\"button\" aria-label=\"Левая зона хвата\">\n <path class=\"grip-panel\" d=\"M101 354Q91 392 119 420Q145 444 174 424L204 396Q164 406 133 385Q115 372 101 354Z\"/>\n <path class=\"grip-ridge\" d=\"M111 378Q129 399 151 405M119 366Q140 390 163 395M126 356Q148 379 174 384\"/>\n <path class=\"hit\" d=\"M98 350Q84 395 116 425Q146 452 180 430L214 393Q169 411 129 383Q111 369 98 350Z\"/>\n</g>\n<g class=\"control\" data-control=\"grip-right\" data-name=\"Правая рукоятка / Grip\" data-kind=\"grip\" tabindex=\"0\" role=\"button\" aria-label=\"Правая зона хвата\">\n <path class=\"grip-panel\" d=\"M799 354Q809 392 781 420Q755 444 726 424L696 396Q736 406 767 385Q785 372 799 354Z\"/>\n <path class=\"grip-ridge\" d=\"M789 378Q771 399 749 405M781 366Q760 390 737 395M774 356Q752 379 726 384\"/>\n <path class=\"hit\" d=\"M802 350Q816 395 784 425Q754 452 720 430L686 393Q731 411 771 383Q789 369 802 350Z\"/>\n</g>\n<!-- Dpad -->\n<g transform=\"translate(-45 0)\" aria-label=\"D-pad visual\">\n <path class=\"button-cap\" d=\"M189 177h44v-44q0-7 7-7h14q7 0 7 7v44h44q7 0 7 7v14q0 7-7 7h-44v44q0 7-7 7h-14q-7 0-7-7v-44h-44q-7 0-7-7v-14q0-7 7-7Z\"/>\n <path class=\"hardware-hi\" d=\"M196 182H232Q238 182 238 176V134 M258 134V176Q258 182 264 182H305 M305 200H264Q258 200 258 206V249 M238 249V206Q238 200 232 200H196\"/>\n</g>\n<g transform=\"translate(-45 0)\" class=\"control\" data-control=\"dpad-up\" data-name=\"D-pad / Вверх\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"D-pad вверх\"><path class=\"hit\" d=\"M240 128h14q6 0 6 6v43h-26v-43q0-6 6-6Z\"/></g>\n<g transform=\"translate(-45 0)\" class=\"control\" data-control=\"dpad-down\" data-name=\"D-pad / Вниз\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"D-pad вниз\"><path class=\"hit\" d=\"M234 201h26v47q0 7-6 7h-14q-6 0-6-7Z\"/></g>\n<g transform=\"translate(-45 0)\" class=\"control\" data-control=\"dpad-left\" data-name=\"D-pad / Влево\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"D-pad влево\"><path class=\"hit\" d=\"M192 180h40v24h-34q-6 0-6-6v-12q0-6 6-6Z\"/></g>\n<g transform=\"translate(-45 0)\" class=\"control\" data-control=\"dpad-right\" data-name=\"D-pad / Вправо\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"D-pad вправо\"><path class=\"hit\" d=\"M264 180h40q6 0 6 6v12q0 6-6 6h-40Z\"/></g>\n<!-- Touchpads -->\n<g class=\"control\" data-control=\"touch-left\" data-name=\"Левый квадратный тачпад\" data-kind=\"touch\" tabindex=\"0\" role=\"button\" aria-label=\"Левый квадратный тачпад\">\n<rect class=\"hit\" x=\"264\" y=\"254\" width=\"132\" height=\"132\" rx=\"23\" transform=\"rotate(5 330 320)\"/><rect class=\"touch-surface\" x=\"271\" y=\"261\" width=\"118\" height=\"118\" rx=\"20\" transform=\"rotate(5 330 320)\"/><rect class=\"touch-inner\" x=\"280\" y=\"270\" width=\"100\" height=\"100\" rx=\"16\" transform=\"rotate(5 330 320)\"/><path class=\"hardware-hi\" d=\"M290 281Q330 287 370 288\" transform=\"rotate(5 330 320)\"/>\n</g>\n<g class=\"control\" data-control=\"touch-right\" data-name=\"Правый квадратный тачпад\" data-kind=\"touch\" tabindex=\"0\" role=\"button\" aria-label=\"Правый квадратный тачпад\">\n<rect class=\"hit\" x=\"504\" y=\"254\" width=\"132\" height=\"132\" rx=\"23\" transform=\"rotate(-5 570 320)\"/><rect class=\"touch-surface\" x=\"511\" y=\"261\" width=\"118\" height=\"118\" rx=\"20\" transform=\"rotate(-5 570 320)\"/><rect class=\"touch-inner\" x=\"520\" y=\"270\" width=\"100\" height=\"100\" rx=\"16\" transform=\"rotate(-5 570 320)\"/><path class=\"hardware-hi\" d=\"M610 281Q570 287 530 288\" transform=\"rotate(-5 570 320)\"/>\n</g>\n<!-- Sticks -->\n<g class=\"control\" data-control=\"stick-left\" data-name=\"Левый стик (нажатие L3)\" data-kind=\"analog\" tabindex=\"0\" role=\"button\" aria-label=\"Левый стик\">\n<circle class=\"hit\" cx=\"334\" cy=\"218\" r=\"58\"/><circle class=\"stick-ring\" cx=\"334\" cy=\"218\" r=\"48\"/><circle class=\"stick-cap\" cx=\"334\" cy=\"218\" r=\"39\"/><circle class=\"hardware-hi\" cx=\"334\" cy=\"218\" r=\"30\"/>\n</g>\n<g class=\"control\" data-control=\"stick-right\" data-name=\"Правый стик (нажатие R3)\" data-kind=\"analog\" tabindex=\"0\" role=\"button\" aria-label=\"Правый стик\">\n<circle class=\"hit\" cx=\"566\" cy=\"218\" r=\"58\"/><circle class=\"stick-ring\" cx=\"566\" cy=\"218\" r=\"48\"/><circle class=\"stick-cap\" cx=\"566\" cy=\"218\" r=\"39\"/><circle class=\"hardware-hi\" cx=\"566\" cy=\"218\" r=\"30\"/>\n</g>\n<!-- ABXY -->\n<g class=\"control\" data-control=\"button-y\" data-name=\"Y\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Кнопка Y\"><circle class=\"hit\" cx=\"707\" cy=\"143\" r=\"29\"/><circle class=\"button-cap\" cx=\"707\" cy=\"143\" r=\"21\"/><text class=\"glyph\" x=\"707\" y=\"144\">Y</text></g>\n<g class=\"control\" data-control=\"button-x\" data-name=\"X\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Кнопка X\"><circle class=\"hit\" cx=\"666\" cy=\"184\" r=\"29\"/><circle class=\"button-cap\" cx=\"666\" cy=\"184\" r=\"21\"/><text class=\"glyph\" x=\"666\" y=\"185\">X</text></g>\n<g class=\"control\" data-control=\"button-b\" data-name=\"B\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Кнопка B\"><circle class=\"hit\" cx=\"748\" cy=\"184\" r=\"29\"/><circle class=\"button-cap\" cx=\"748\" cy=\"184\" r=\"21\"/><text class=\"glyph\" x=\"748\" y=\"185\">B</text></g>\n<g class=\"control\" data-control=\"button-a\" data-name=\"A\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Кнопка A\"><circle class=\"hit\" cx=\"707\" cy=\"225\" r=\"29\"/><circle class=\"button-cap\" cx=\"707\" cy=\"225\" r=\"21\"/><text class=\"glyph\" x=\"707\" y=\"226\">A</text></g>\n<!-- Menu and system -->\n<g class=\"control\" data-control=\"view\" data-name=\"View / Back\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"View\"><rect class=\"hit\" x=\"252\" y=\"99\" width=\"54\" height=\"31\" rx=\"12\"/><rect class=\"hardware\" x=\"258\" y=\"105\" width=\"42\" height=\"19\" rx=\"8\"/><path class=\"hardware-hi\" d=\"M269 110h20m-20 8h13\"/></g>\n<g class=\"control\" data-control=\"menu\" data-name=\"Menu / Start\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Menu\"><rect class=\"hit\" x=\"594\" y=\"99\" width=\"54\" height=\"31\" rx=\"12\"/><rect class=\"hardware\" x=\"600\" y=\"105\" width=\"42\" height=\"19\" rx=\"8\"/><path class=\"hardware-hi\" d=\"M612 111h18m-18 6h18m-18 6h18\"/></g>\n<g class=\"control\" data-control=\"steam\" data-name=\"Steam / Guide\" data-kind=\"system\" tabindex=\"0\" role=\"button\" aria-label=\"Steam Guide button\"><circle class=\"hit\" cx=\"450\" cy=\"143\" r=\"26\"/><circle class=\"hardware\" cx=\"450\" cy=\"143\" r=\"19\"/></g>\n<g class=\"control\" data-control=\"status-led\" data-name=\"Status LED\" data-kind=\"system\" tabindex=\"0\" role=\"button\" aria-label=\"Индикатор состояния\"><circle class=\"hit\" cx=\"450\" cy=\"87\" r=\"12\"/><circle cx=\"450\" cy=\"87\" r=\"5\" fill=\"#3fa5ce\" stroke=\"#152b3b\" stroke-width=\"2\"/><text class=\"label\" x=\"450\" y=\"65\" text-anchor=\"middle\">STATUS</text></g>\n<g class=\"control\" data-control=\"quick-access\" data-name=\"Quick access / системная кнопка\" data-kind=\"system\" tabindex=\"0\" role=\"button\" aria-label=\"Quick access\"><rect class=\"hit\" x=\"411\" y=\"321\" width=\"78\" height=\"35\" rx=\"15\"/><rect class=\"hardware\" x=\"420\" y=\"328\" width=\"60\" height=\"20\" rx=\"9\"/><circle cx=\"437\" cy=\"338\" r=\"2\" fill=\"#c7d4dc\"/><circle cx=\"450\" cy=\"338\" r=\"2\" fill=\"#c7d4dc\"/><circle cx=\"463\" cy=\"338\" r=\"2\" fill=\"#c7d4dc\"/></g>\n<text class=\"label\" x=\"334\" y=\"286\" text-anchor=\"middle\">L3</text><text class=\"label\" x=\"566\" y=\"286\" text-anchor=\"middle\">R3</text>\n</svg>"
const topSvg = "<svg class=\"controller\" viewBox=\"0 0 900 410\" role=\"img\" aria-label=\"Верхняя грань контроллера с бамперами, триггерами и USB-C\">\n<defs>\n<linearGradient id=\"topBodyGrad\" x1=\"0\" y1=\"0\" x2=\"0.2\" y2=\"1\"><stop stop-color=\"#f1f4f5\"/><stop offset=\".55\" stop-color=\"#cbd5db\"/><stop offset=\"1\" stop-color=\"#9baab4\"/></linearGradient>\n<linearGradient id=\"topButtonGrad\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop stop-color=\"#607887\"/><stop offset=\"1\" stop-color=\"#263946\"/></linearGradient>\n</defs>\n<path class=\"shell\" d=\"M104 150Q130 106 207 98L330 86Q450 72 570 86L693 98Q770 106 796 150L820 240Q833 279 793 300L704 332Q450 367 196 332L107 300Q67 279 80 240Z\"/>\n<path class=\"shell-hi\" d=\"M119 154Q143 119 210 111L333 99Q450 85 567 99L690 111Q757 119 781 154L803 238Q812 267 781 283L697 314Q450 347 203 314L119 283Q88 267 97 238Z\"/>\n<path class=\"seam\" d=\"M125 204Q450 226 775 204M160 285Q450 324 740 285\"/>\n<path class=\"detail\" d=\"M230 107Q210 136 230 166M670 107Q690 136 670 166\"/>\n<g class=\"control\" data-control=\"bumper-left\" data-name=\"Левый бампер (LB)\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Левый бампер\"><path class=\"hit\" d=\"M156 105Q178 79 242 78L348 77Q365 77 365 95L360 129Q358 143 342 144L215 151Q177 153 157 136Z\"/><path class=\"top-button-cap\" d=\"M164 109Q185 88 244 87L344 86Q354 86 353 99L350 123Q349 133 337 134L216 142Q183 144 166 130Z\"/><path class=\"hardware-hi\" d=\"M190 111Q251 98 324 100\"/><text class=\"glyph\" x=\"260\" y=\"119\">LB</text></g>\n<g class=\"control\" data-control=\"bumper-right\" data-name=\"Правый бампер (RB)\" data-kind=\"digital\" tabindex=\"0\" role=\"button\" aria-label=\"Правый бампер\"><path class=\"hit\" d=\"M744 105Q722 79 658 78L552 77Q535 77 535 95L540 129Q542 143 558 144L685 151Q723 153 743 136Z\"/><path class=\"top-button-cap\" d=\"M736 109Q715 88 656 87L556 86Q546 86 547 99L550 123Q551 133 563 134L684 142Q717 144 734 130Z\"/><path class=\"hardware-hi\" d=\"M710 111Q649 98 576 100\"/><text class=\"glyph\" x=\"640\" y=\"119\">RB</text></g>\n<g class=\"control\" data-control=\"trigger-left\" data-name=\"Левый триггер (LT)\" data-kind=\"analog\" tabindex=\"0\" role=\"button\" aria-label=\"Левый триггер\"><path class=\"hit\" d=\"M100 171Q111 123 161 123L239 142Q267 151 262 181L250 235Q241 262 210 258L130 239Q88 229 100 171Z\"/><path class=\"hardware\" d=\"M110 174Q121 137 160 137L229 153Q250 159 246 184L236 226Q230 242 208 237L139 222Q101 214 110 174Z\"/><path class=\"hardware-hi\" d=\"M128 174Q146 157 222 175\"/><text class=\"glyph\" x=\"177\" y=\"198\">LT</text></g>\n<g class=\"control\" data-control=\"trigger-right\" data-name=\"Правый триггер (RT)\" data-kind=\"analog\" tabindex=\"0\" role=\"button\" aria-label=\"Правый триггер\"><path class=\"hit\" d=\"M800 171Q789 123 739 123L661 142Q633 151 638 181L650 235Q659 262 690 258L770 239Q812 229 800 171Z\"/><path class=\"hardware\" d=\"M790 174Q779 137 740 137L671 153Q650 159 654 184L664 226Q670 242 692 237L761 222Q799 214 790 174Z\"/><path class=\"hardware-hi\" d=\"M772 174Q754 157 678 175\"/><text class=\"glyph\" x=\"723\" y=\"198\">RT</text></g>\n<g class=\"hardware-port\" aria-label=\"USB-C: физический разъём, не интерактивный элемент\" style=\"pointer-events:none\"><rect class=\"hardware\" x=\"411\" y=\"199\" width=\"78\" height=\"29\" rx=\"13\"/><rect x=\"426\" y=\"207\" width=\"48\" height=\"13\" rx=\"6\" fill=\"#0e1921\" stroke=\"#a4b5c0\" stroke-width=\"1.2\"/><text class=\"label\" x=\"450\" y=\"257\" text-anchor=\"middle\">USB-C</text></g>\n<!-- Pairing/service button intentionally omitted from the top-edge view. -->\n<text class=\"label\" x=\"450\" y=\"38\" text-anchor=\"middle\">TOP EDGE / SHOULDER CONTROLS</text>\n<text class=\"label\" x=\"177\" y=\"278\" text-anchor=\"middle\">LEFT GRIP</text><text class=\"label\" x=\"723\" y=\"278\" text-anchor=\"middle\">RIGHT GRIP</text>\n</svg>"
const backSvg = "<svg class=\"controller\" viewBox=\"0 0 900 530\" role=\"img\" aria-label=\"Задняя сторона контроллера с поднятым центральным мостом и четырьмя лепестками\">\n<defs>\n<linearGradient id=\"backBodyGrad\" x1=\"0\" y1=\"0\" x2=\"0.2\" y2=\"1\"><stop stop-color=\"#f1f4f5\"/><stop offset=\".55\" stop-color=\"#cbd5db\"/><stop offset=\"1\" stop-color=\"#9baab4\"/></linearGradient>\n<linearGradient id=\"backPaddleGrad\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop stop-color=\"#6c8391\"/><stop offset=\"1\" stop-color=\"#263946\"/></linearGradient>\n</defs>\n<path class=\"shell\" d=\"M145 110Q169 62 273 60H627Q731 62 755 110L820 363Q840 444 780 464Q722 483 678 440L634 399C620 378 603 350 578 350H322C297 350 280 378 266 399L222 440Q178 483 120 464Q60 444 80 363Z\"/>\n<path class=\"shell-hi\" d=\"M159 116Q184 76 274 76H626Q716 76 741 116L805 360Q824 426 774 447Q726 465 688 427L644 387C628 365 605 337 578 337H322C295 337 272 365 256 387L212 427Q174 465 126 447Q76 426 95 360Z\"/>\n<path class=\"seam\" d=\"M450 81V337M132 334Q290 300 450 321Q610 300 768 334M195 410Q236 360 284 354H616Q664 360 705 410\"/>\n<!-- Puck / magnetic mounting assembly removed from this revision. -->\n<!-- Paddles -->\n<g class=\"control\" data-control=\"paddle-left-1\" data-name=\"Левый внутренний лепесток (P1)\" data-kind=\"back\" tabindex=\"0\" role=\"button\" aria-label=\"Левый внутренний лепесток P1\"><path class=\"hit\" d=\"M270 218Q295 192 322 214L337 269Q339 294 314 305L286 299Q263 289 260 260Z\"/><path class=\"back-button-cap\" d=\"M276 226Q297 207 315 222L327 267Q328 286 309 291L289 286Q274 279 271 258Z\"/><path class=\"hardware-hi\" d=\"M282 237Q298 222 313 231\"/><text class=\"glyph\" x=\"300\" y=\"261\">P1</text></g>\n<g class=\"control\" data-control=\"paddle-left-2\" data-name=\"Левый внешний лепесток (P2)\" data-kind=\"back\" tabindex=\"0\" role=\"button\" aria-label=\"Левый внешний лепесток P2\"><path class=\"hit\" d=\"M225 317Q247 289 274 309L287 369Q287 393 264 405L237 397Q214 386 214 358Z\"/><path class=\"back-button-cap\" d=\"M231 325Q249 303 267 317L277 367Q277 384 259 391L241 385Q226 377 225 354Z\"/><path class=\"hardware-hi\" d=\"M237 335Q252 319 266 328\"/><text class=\"glyph\" x=\"251\" y=\"356\">P2</text></g>\n<g class=\"control\" data-control=\"paddle-right-1\" data-name=\"Правый внутренний лепесток (P3)\" data-kind=\"back\" tabindex=\"0\" role=\"button\" aria-label=\"Правый внутренний лепесток P3\"><path class=\"hit\" d=\"M630 218Q605 192 578 214L563 269Q561 294 586 305L614 299Q637 289 640 260Z\"/><path class=\"back-button-cap\" d=\"M624 226Q603 207 585 222L573 267Q572 286 591 291L611 286Q626 279 629 258Z\"/><path class=\"hardware-hi\" d=\"M618 237Q602 222 587 231\"/><text class=\"glyph\" x=\"600\" y=\"261\">P3</text></g>\n<g class=\"control\" data-control=\"paddle-right-2\" data-name=\"Правый внешний лепесток (P4)\" data-kind=\"back\" tabindex=\"0\" role=\"button\" aria-label=\"Правый внешний лепесток P4\"><path class=\"hit\" d=\"M675 317Q653 289 626 309L613 369Q613 393 636 405L663 397Q686 386 686 358Z\"/><path class=\"back-button-cap\" d=\"M669 325Q651 303 633 317L623 367Q623 384 641 391L659 385Q674 377 675 354Z\"/><path class=\"hardware-hi\" d=\"M663 335Q648 319 634 328\"/><text class=\"glyph\" x=\"649\" y=\"356\">P4</text></g>\n<!-- screws / sensor pads -->\n<text class=\"label\" x=\"450\" y=\"500\" text-anchor=\"middle\">REAR SHELL / PADDLE INPUTS</text>\n</svg>"

let selectedControl = ''

const controlSettings: Record<string, string[]> = {
  'grip-left': ['steamGripRumble', 'steamGripRumbleIntensity', 'steamGyroEnabled', 'steamGyroLeftGrip', 'steamGyroSensitivity', 'steamGyroDeadzone', 'steamGyroInvertX', 'steamGyroInvertY'],
  'grip-right': ['steamGripRumble', 'steamGripRumbleIntensity', 'steamGyroEnabled', 'steamGyroRightGrip', 'steamGyroSensitivity', 'steamGyroDeadzone', 'steamGyroInvertX', 'steamGyroInvertY'],
  'dpad-up': ['steamLeftEnabled', 'steamLeftMode', 'steamLeftAlgorithm', 'steamLeftSensitivity', 'steamLeftDeadzone'],
  'dpad-down': ['steamLeftEnabled', 'steamLeftMode', 'steamLeftAlgorithm', 'steamLeftSensitivity', 'steamLeftDeadzone'],
  'dpad-left': ['steamLeftEnabled', 'steamLeftMode', 'steamLeftAlgorithm', 'steamLeftSensitivity', 'steamLeftDeadzone'],
  'dpad-right': ['steamLeftEnabled', 'steamLeftMode', 'steamLeftAlgorithm', 'steamLeftSensitivity', 'steamLeftDeadzone'],
  'touch-left': ['steamLeftEnabled', 'steamLeftMode', 'steamLeftAlgorithm', 'steamLeftSensitivity', 'steamLeftDeadzone', 'steamHaptics', 'steamHapticIntensity'],
  'touch-right': ['steamRightEnabled', 'steamRightSensitivity', 'steamHaptics', 'steamHapticIntensity', 'steamGyroEnabled', 'steamGyroRightPad', 'steamGyroSensitivity', 'steamGyroDeadzone', 'steamGyroInvertX', 'steamGyroInvertY'],
  'stick-left': ['steamGyroEnabled', 'steamGyroLeftStick', 'steamGyroSensitivity', 'steamGyroDeadzone', 'steamGyroInvertX', 'steamGyroInvertY'],
  'stick-right': ['steamGyroEnabled', 'steamGyroRightStick', 'steamGyroSensitivity', 'steamGyroDeadzone', 'steamGyroInvertX', 'steamGyroInvertY'],
  'paddle-left-1': ['steamPaddleLeftTop'],
  'paddle-left-2': ['steamPaddleLeftBottom'],
  'paddle-right-1': ['steamPaddleRightTop'],
  'paddle-right-2': ['steamPaddleRightBottom'],
}

const controlNames: Record<string, string> = {
  'grip-left': 'Левая рукоятка',
  'grip-right': 'Правая рукоятка',
  'touch-left': 'Левый тачпад',
  'touch-right': 'Правый тачпад',
  'stick-left': 'Левый стик',
  'stick-right': 'Правый стик',
}

export function renderSteamControllerMap(): string {
  const unmapped = steamControllerFields.filter(key => key !== 'steamController' && !Object.values(controlSettings).some(keys => keys.includes(key)))
  return `
    <div class="steam-controller-config">
      <div class="steam-controller-master">
        ${renderFieldByKey('steamController')}
        <p class="setting-desc">${tx('Выберите элемент на схеме, чтобы открыть его настройки справа. Параметры сохраняются через обычную конфигурацию лаунчера.')}</p>
      </div>
      <div class="steam-controller-layout">
        <section class="steam-controller-stage" aria-label="${tx('Steam Controller diagram')}">
          <div class="steam-controller-views" role="group" aria-label="${tx('Controller view')}">
            <button type="button" class="view-tab" data-steam-view="front" aria-pressed="true">${tx('Front')}</button>
            <button type="button" class="view-tab" data-steam-view="top" aria-pressed="false">${tx('Top')}</button>
            <button type="button" class="view-tab" data-steam-view="back" aria-pressed="false">${tx('Back')}</button>
          </div>
          <div class="steam-controller-drawing">
            <div class="steam-controller-view active" data-steam-view-panel="front">${frontSvg}</div>
            <div class="steam-controller-view" data-steam-view-panel="top" hidden>${topSvg}</div>
            <div class="steam-controller-view" data-steam-view-panel="back" hidden>${backSvg}</div>
          </div>
          <p class="steam-controller-hint">${tx('Кликабельные зоны схемы открывают соответствующие параметры.')}</p>
        </section>
        <aside class="steam-controller-inspector" aria-live="polite">
          <h3 id="steam-controller-selected-name">${tx('Выберите элемент')}</h3>
          <p class="steam-controller-selected-meta" id="steam-controller-selected-meta">${tx('Настройки появятся здесь, рядом со схемой.')}</p>
          <div id="steam-controller-control-settings">
            <p class="setting-desc">${tx('Нажмите на тачпад, стик, рукоятку или лепесток на схеме.')}</p>
          </div>
        </aside>
      </div>
      ${unmapped.length ? `<div class="steam-controller-extra"><h3>${tx('Дополнительные настройки')}</h3>${unmapped.map(renderFieldByKey).join('')}</div>` : ''}
    </div>`
}

export function restoreSteamControllerSelection(): void {
  if (selectedControl) selectSteamControllerControl(selectedControl)
}

export function setSteamControllerView(view: string): void {
  if (!['front', 'top', 'back'].includes(view)) return
  selectedControl = ''
  document.querySelectorAll<HTMLElement>('[data-steam-view-panel]').forEach(panel => {
    const active = panel.dataset.steamViewPanel === view
    panel.hidden = !active
    panel.classList.toggle('active', active)
  })
  document.querySelectorAll<HTMLButtonElement>('[data-steam-view]').forEach(button => {
    button.setAttribute('aria-pressed', String(button.dataset.steamView === view))
  })
  document.querySelectorAll<SVGElement>('.steam-controller-view .control.selected').forEach(node => {
    node.classList.remove('selected')
    node.setAttribute('aria-pressed', 'false')
  })
  const name = document.getElementById('steam-controller-selected-name')
  const meta = document.getElementById('steam-controller-selected-meta')
  const settings = document.getElementById('steam-controller-control-settings')
  if (name) name.textContent = 'Выберите элемент'
  if (meta) meta.textContent = 'Настройки появятся здесь, рядом со схемой.'
  if (settings) settings.innerHTML = '<p class="setting-desc">Нажмите на элемент на схеме.</p>'
}

export function selectSteamControllerControl(control: string): void {
  selectedControl = control
  const selected = document.querySelector<SVGElement>(`[data-control="${CSS.escape(control)}"]`)
  if (!selected || !selected.closest('.steam-controller-config')) return
  document.querySelectorAll<SVGElement>('.steam-controller-config .control.selected').forEach(node => {
    node.classList.remove('selected')
    node.setAttribute('aria-pressed', 'false')
  })
  selected.classList.add('selected')
  selected.setAttribute('aria-pressed', 'true')

  const name = selected.dataset.name || controlNames[control] || control
  const keys = controlSettings[control] ?? []
  const title = document.getElementById('steam-controller-selected-name')
  const meta = document.getElementById('steam-controller-selected-meta')
  const host = document.getElementById('steam-controller-control-settings')
  if (title) title.textContent = name
  if (meta) meta.textContent = `${control.toUpperCase()} · ${selected.dataset.kind ?? 'control'}`
  if (!host) return
  host.innerHTML = keys.length
    ? keys.map(renderFieldByKey).join('')
    : `<p class="setting-desc">${esc(tx('Для этого элемента пока нет отдельной пользовательской настройки в конфигурации лаунчера.'))}</p>`
}
