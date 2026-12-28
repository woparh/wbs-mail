/** In-app legal documents: privacy policy, user agreement, MIT license and third-party notices.
 *  The same texts are published in the repository as PRIVACY.md, TERMS.md, LICENSE and
 *  THIRD-PARTY-NOTICES.md; these bundled copies work offline and never load remote content. */

export type LegalDocId = "privacy" | "terms" | "license" | "third-party";

/**
 * Revision of the bundled legal documents stored when the user accepts them. Like WBS Kit, the
 * documents are accepted once on first launch and updates never ask for consent again, so a new
 * revision does not re-trigger the acceptance window.
 */
export const LEGAL_VERSION = "2026-12-28.3";

export interface LegalSection {
  heading: string;
  paragraphs?: string[];
  bullets?: string[];
}

export interface LegalDoc {
  id: LegalDocId;
  title: string;
  subtitle: string;
  updated: string;
  intro: string;
  sections: LegalSection[];
}

export const LEGAL_DOCS: Record<LegalDocId, LegalDoc> = {
  privacy: {
    id: "privacy",
    title: "Политика конфиденциальности",
    subtitle: "WBS Mail · WopBlockStudio",
    updated: "28 декабря 2026 (ред. 2)",
    intro:
      "WBS Mail — почтовый клиент, который работает с вашей почтой напрямую: между вашим устройством и выбранным вами почтовым сервисом. Мы не продаём данные, не показываем рекламу и не отправляем телеметрию. Ниже подробно описано, какие данные остаются на устройстве, а какие передаются по сети и кому.",
    sections: [
      {
        heading: "1. Кто обрабатывает данные",
        paragraphs: [
          "Приложение WBS Mail разрабатывает и поддерживает WopBlockStudio (WBS), сайт https://wopblockstudio.ru. Исходный код открыт на GitHub: https://github.com/woparh/wbs-mail. По вопросам конфиденциальности пишите в Issues репозитория или через сайт WopBlockStudio.",
        ],
      },
      {
        heading: "2. Какие данные хранятся на устройстве",
        bullets: [
          "Настройки интерфейса: тема, акцент, просмотренные версии, выбранная папка и принятая версия условий — в локальном хранилище приложения (localStorage WebView).",
          "Настройки подключённых ящиков: адрес, отображаемое имя, серверы IMAP/SMTP, логин, тип входа и цвет — в локальной базе SQLite в папке данных приложения (на Windows: %APPDATA%\\ru.wopblockstudio.mail\\wbs-mail.sqlite3; на Android — приватная папка приложения).",
          "Локальный кеш писем, папок, вложений, очереди действий и исходящих — в той же базе SQLite. Это копия части вашего почтового ящика, нужная для быстрого поиска и работы без сети.",
        ],
      },
      {
        heading: "3. Пароли и токены",
        bullets: [
          "На Windows пароли приложений и OAuth-токены хранятся только в Windows Credential Manager (служба «wbs-mail») и никогда не записываются в SQLite, журналы или репозиторий.",
          "На Android пароли приложений и OAuth-токены шифруются ключом AES-256-GCM, который создаётся и хранится в Android Keystore и не покидает устройство. В приватных настройках приложения хранится только зашифрованный блок (случайный IV и шифртекст); в SQLite, журналы и репозиторий пароли и токены не записываются.",
          "OAuth-приложения провайдеров задаются разработчиком через переменные окружения WBSMAIL_*_CLIENT_ID/_CLIENT_SECRET и в сборку не встраиваются.",
        ],
      },
      {
        heading: "4. Какие данные передаются по сети и кому",
        bullets: [
          "Вашему почтовому провайдеру (например, Gmail, Яндекс Почте, VK Mail, Outlook, iCloud, Yahoo или вашему серверу): письма, папки, флаги, вложения и другие действия, которые вы выполняете, — по протоколам IMAP и SMTP с TLS/STARTTLS. Эти данные обрабатываются по политике выбранного провайдера.",
          "Серверу авторизации провайдера — при входе через браузер (OAuth 2.0 + PKCE): код авторизации и токены. OAuth-вход открывается в системном браузере, WBS Mail получает только результат через локальный адрес 127.0.0.1:53682.",
          "GitHub Releases (github.com, принадлежит Microsoft) — при проверке и установке обновлений на Windows, а также когда вы сами открываете ссылки на GitHub. Передаётся стандартный HTTP-запрос (IP-адрес, версия приложения в заголовке); содержимое почты не передаётся.",
        ],
      },
      {
        heading: "5. Чего WBS Mail не делает",
        bullets: [
          "Не отправляет аналитику, статистику использования, отчёты о сбоях и содержимое писем разработчику или третьим лицам.",
          "Не продаёт и не передаёт данные третьим лицам для рекламы или профилирования.",
          "Не загружает внешние изображения и cid:-картинки из писем: они заменяются заглушками. HTML письма очищается по белому списку и показывается в sandbox-iframe без скриптов.",
          "Не открывает ссылки из писем автоматически: при нажатии показывается адрес ссылки, открыть его можно вручную в браузере.",
        ],
      },
      {
        heading: "6. Локальные файлы и вложения",
        paragraphs: [
          "WBS Mail читает файл только тогда, когда вы сами выбрали его в диалоге или перетащили в окно для отправки. Файл кодируется в base64 и отправляется через SMTP вашего ящика как вложение; на диск в другое место он не копируется. На Android файлы выбираются системным пикером документов.",
        ],
      },
      {
        heading: "7. Срок хранения и удаление данных",
        bullets: [
          "Письма и папки хранятся на устройстве, пока вы не удалите ящик или не очистите данные приложения.",
          "Удаление ящика в «Настройки → Почта» стирает его локальный кеш, папки, очередь, исходящие и сохранённый пароль/токен из Windows Credential Manager или Android Keystore. Письма на сервере провайдера при этом не удаляются.",
          "Полное удаление: удалите приложение и папку %APPDATA%\\ru.wopblockstudio.mail на Windows (на Android — очистите данные приложения в системных настройках).",
        ],
      },
      {
        heading: "8. Безопасность",
        paragraphs: [
          "Соединения с почтовыми серверами возможны только через TLS или STARTTLS; открытый текст в модели подключения не предусмотрен. Пароли и токены не попадают в базу писем, журналы и репозиторий; на Android они дополнительно шифруются ключом Android Keystore. Обновления на Windows подписываются цифровой подписью и проверяются перед установкой. При этом ни одно приложение не может гарантировать абсолютную защиту: храните пароли приложений и резервные коды в надёжном месте и не публикуйте их в Issues.",
        ],
      },
      {
        heading: "9. Дети",
        paragraphs: [
          "WBS Mail не предназначен специально для детей и не собирает намеренно данные о возрасте. Почтовый аккаунт ребёнка должен использоваться с согласия родителей и по правилам почтового провайдера.",
        ],
      },
      {
        heading: "10. Изменения политики",
        paragraphs: [
          "При изменении способов обработки данных мы обновим эту политику в приложении и в репозитории, указав дату. Существенные изменения по возможности будут описаны в разделе «Что нового».",
        ],
      },
    ],
  },
  terms: {
    id: "terms",
    title: "Пользовательское соглашение",
    subtitle: "WBS Mail · WopBlockStudio",
    updated: "28 декабря 2026",
    intro:
      "Используя WBS Mail, вы соглашаетесь с условиями ниже. Если вы не согласны с ними, не используйте приложение. Пожалуйста, прочитайте соглашение целиком: оно короткое и написано простым языком.",
    sections: [
      {
        heading: "1. О приложении",
        paragraphs: [
          "WBS Mail — почтовый клиент для Windows и Android, работающий с почтовыми сервисами по протоколам IMAP/SMTP. Правообладатель приложения, названия и фирменного оформления — WopBlockStudio (WBS). Исходный код опубликован на GitHub под лицензией MIT (см. раздел «Лицензия»).",
        ],
      },
      {
        heading: "2. Лицензия на использование",
        paragraphs: [
          "Вам предоставляется бесплатное неисключительное право устанавливать и использовать приложение на принадлежащих вам или доступных вам устройствах, в личных и рабочих целях. Исходный код можно изучать, изменять и распространять на условиях лицензии MIT. Название WBS Mail, логотипы WBS Mail, иконки и шрифт ANS-Regular являются фирменными материалами WopBlockStudio и не могут использоваться как собственный бренд в переименованных сборках.",
        ],
      },
      {
        heading: "3. Ваши обязанности",
        bullets: [
          "Вы отвечаете за сохранность паролей, паролей приложений, OAuth-токенов и резервных кодов своего почтового ящика.",
          "Вы соблюдаете правила выбранного почтового провайдера и не используете приложение для массовых рассылок, спама, фишинга и иных противоправных действий.",
          "Вы понимаете, что письма и вложения передаются через сторонние сервисы (ваш почтовый провайдер, GitHub при обновлении), и их доступность не зависит от WBS Mail.",
          "Нельзя обходить технические ограничения безопасности приложения, подменять подписанные обновления и распространять изменённые сборки под видом официальных.",
        ],
      },
      {
        heading: "4. Пароли и доступы",
        paragraphs: [
          "WBS Mail не запрашивает и не хранит основной пароль от почтового ящика: для входа используются пароли приложений или OAuth-авторизация. Никогда не отправляйте пароли и коды в Issues, скриншоты с ними или в переписку. Для отзыва доступа удалите приложение из списка доверенных в настройках провайдера и удалите ящик в «Настройки → Почта».",
        ],
      },
      {
        heading: "5. Обновления и доступность",
        paragraphs: [
          "Приложение может автоматически проверять и устанавливать обновления на Windows из GitHub Releases. Обновления подписываются, но мы не гарантируем бесперебойную работу GitHub, отсутствие ошибок и совместимость с любыми версиями Windows/Android. Мы можем изменять, приостанавливать или прекращать поддержку отдельных версий.",
        ],
      },
      {
        heading: "6. Отказ от гарантий и ответственность",
        paragraphs: [
          "Приложение предоставляется «как есть» и «как доступно». В пределах, разрешённых законом, WopBlockStudio не несёт ответственности за прямые или косвенные убытки, потерю писем, данных или доступа к ящику, возникшие из-за ошибок приложения, действий провайдера, сбоев сети или ваших действий. Перед важными операциями сохраняйте резервные копии писем средствами провайдера. Ограничения не исключают ответственность, которую нельзя исключить по закону.",
        ],
      },
      {
        heading: "7. Открытый код и сторонние компоненты",
        paragraphs: [
          "Приложение использует открытые библиотеки Rust и JavaScript, а также шрифт ANS-Regular. Перечень и лицензии приведены в разделе «Сторонние компоненты» и в файле THIRD-PARTY-NOTICES.md репозитория. Условия лицензий сторонних компонентов имеют приоритет в части, относящейся к этим компонентам.",
        ],
      },
      {
        heading: "8. Изменения соглашения",
        paragraphs: [
          "Мы можем обновлять соглашение вместе с новыми версиями приложения. Продолжение использования после публикации новой редакции означает согласие с ней. Актуальная редакция всегда доступна в «Настройки → О программе → Пользовательское соглашение».",
        ],
      },
    ],
  },
  license: {
    id: "license",
    title: "Лицензия MIT",
    subtitle: "Исходный код WBS Mail",
    updated: "28 декабря 2026",
    intro:
      "Исходный код WBS Mail распространяется по лицензии MIT. Вы можете свободно использовать, копировать, изменять, объединять, публиковать, распространять и продавать копии кода при условии сохранения уведомления об авторских правах и текста лицензии. Название WBS Mail, логотипы, иконки и шрифт ANS-Regular не входят в лицензию MIT и остаются фирменными материалами WopBlockStudio.",
    sections: [
      {
        heading: "Текст лицензии (оригинал)",
        paragraphs: [
          "MIT License",
          "Copyright (c) 2026 WopBlockStudio (WBS)",
          "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:",
          "The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.",
          "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.",
        ],
      },
    ],
  },
  "third-party": {
    id: "third-party",
    title: "Сторонние компоненты",
    subtitle: "Открытые библиотеки и шрифт",
    updated: "28 декабря 2026",
    intro:
      "WBS Mail построен на открытых технологиях. Ниже перечислены основные компоненты и лицензии; полный список зависимостей с версиями находится в Cargo.lock и package-lock.json репозитория.",
    sections: [
      {
        heading: "Оболочка и интерфейс",
        bullets: [
          "Tauri 2 (MIT / Apache-2.0) — оболочка настольного и мобильного приложения, включая официальный плагин автообновления tauri-plugin-updater (MIT / Apache-2.0).",
          "React 19 и React DOM (MIT) — интерфейс пользователя.",
          "Vite 8, TypeScript, @vitejs/plugin-react (MIT / Apache-2.0) — сборка интерфейса.",
          "Rust: tokio, serde, reqwest, rusqlite (SQLite public domain), async-imap, lettre, mail-parser, mail-builder, oauth2, keyring и другие крейты (в основном MIT / Apache-2.0).",
        ],
      },
      {
        heading: "Платформы",
        bullets: [
          "WebView2 (Microsoft) — отображение интерфейса на Windows.",
          "AndroidX, Kotlin, Gradle и компоненты Android SDK (Apache-2.0 / собственные лицензии Android Open Source Project).",
        ],
      },
      {
        heading: "Шрифт и фирменные материалы",
        bullets: [
          "ANS-Regular — фирменный шрифт WBS (WopBlockStudio / WBS Kit), используется в интерфейсе и уведомлениях; права на распространение вне продуктов WopBlockStudio не предоставляются.",
          "Логотип WBS Mail, иконки и словесный знак — материалы WopBlockStudio; лицензия MIT на исходный код не даёт права выдавать переименованные сборки за официальный WBS Mail.",
        ],
      },
    ],
  },
};

export const LEGAL_ORDER: LegalDocId[] = ["privacy", "terms", "license", "third-party"];

/** Plain-text rendering used by the WBS Kit-style scrollable document pane. */
export function legalDocPlainText(doc: LegalDoc): string {
  const parts: string[] = [doc.title, `${doc.subtitle} · редакция от ${doc.updated}`, doc.intro];
  for (const section of doc.sections) {
    parts.push(section.heading);
    if (section.paragraphs?.length) parts.push(section.paragraphs.join("\n\n"));
    if (section.bullets?.length) parts.push(section.bullets.map((item) => `• ${item}`).join("\n"));
  }
  parts.push("© 2026 WopBlockStudio (WBS) · https://wopblockstudio.ru");
  return parts.join("\n\n");
}

/** Documents accepted together on first launch, in reading order. */
export const ACCEPTANCE_DOCS: LegalDoc[] = [LEGAL_DOCS.terms, LEGAL_DOCS.privacy, LEGAL_DOCS.license];

export function legalAcceptanceText(): string {
  return ACCEPTANCE_DOCS.map(legalDocPlainText).join("\n\n────────────────────────\n\n");
}
