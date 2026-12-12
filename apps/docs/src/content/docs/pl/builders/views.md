---
title: Widoki i układy
description: Steruj układem stron rekordów, formularzy i tabel Przeglądarki rekordów za pomocą deklaratywnych bloków i zarejestrowanych komponentów.
---

Widoki są częścią wersji schematu. Opisują wyłącznie układ: które atrybuty się pojawiają, w jakiej kolejności i jak są pogrupowane. Nie mogą uruchamiać kodu. Aplikacja internetowa renderuje znane sobie bloki i zarejestrowane w niej komponenty.

Widoki są opcjonalne. Bez nich aplikacja internetowa pokazuje atrybuty w kolejności deklaracji, z uwzględnieniem [tagów widoczności](/pl/reference/blueprint/#tagi-widoczności).

## Widoki, które może definiować schemat

| Widok | Gdzie się pojawia |
| --- | --- |
| `dropdown_option` | Etykieta rekordu w selektorach, etykietach filtrów i wyszukiwaniu. Wymagany w schematach rekordów. |
| `page_title` | Tytuł karty przeglądarki na stronie rekordu. Gdy go brak, używana jest etykieta `dropdown_option`. |
| `detail` | Strona rekordu, jej podgląd i formularz tworzenia. W tym układzie pola są zarówno wyświetlane, jak i edytowane. |
| `table` | Kolumny wyników w **Przeglądarce rekordów**. |
| `explorer` | Ustawienia domyślne **Przeglądarki rekordów**, np. atrybut wyświetlany w panelu **Przeglądaj według**. |
| `quick_create` | Pola formularza szybkiego tworzenia. Zobacz [Szybkie tworzenie](#szybkie-tworzenie). |
| `linked_create` | Pozycje **Utwórz: …** w menu **Akcje** na stronie rekordu, które tworzą powiązany rekord. Zobacz [Tworzenie powiązanych rekordów](#tworzenie-powiązanych-rekordów). |

Nie ma osobnego widoku edycji: rekordy edytuje się na miejscu w układzie szczegółów. Schemat, który definiuje `views.edit`, zostaje odrzucony.

## Budowanie układu szczegółów

Układ jest drzewem. Kontenery zawierają inne bloki; liście pokazują pole lub treść statyczną. W aplikacji internetowej to drzewo buduje się w formularzach: **Strona rekordu** na karcie **Widoki** [edytora wizualnego](/pl/builders/blueprints/#edytor-wizualny); ta sekcja opisuje YAML, który zapisuje.

| Kontenery | Liście |
| --- | --- |
| `stack` (pionowo), `grid` (responsywne kolumny), `section`, `tabs`, `accordion` | `field`, `relationship_list`, `incoming_relationship_list`, `heading`, `text`, `divider` |

YAML pozwala zapisać to samo drzewo na dwa sposoby. Styl blokowy, z jednym kluczem w wierszu, jest rozwlekły, ale łatwo porównywać jego zmiany:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: title
      - type: grid
        children:
          - type: field
            field: price
          - type: field
            field: stock_on_hand
```

Styl przepływowy, z `{ }` i `[ ]`, jest zwięzły:

```yaml
views:
  detail:
    type: stack
    children:
      - {type: field, field: title}
      - {type: grid, children: [{type: field, field: price}, {type: field, field: stock_on_hand}]}
```

Blok `grid` układa elementy podrzędne obok siebie na szerokich ekranach, a na telefonach w jednej kolumnie. Ma dwie kolumny, chyba że `columns` ustawia od 1 do 4. Siatka z trzema lub czterema kolumnami pokazuje dwie na ekranach średniej szerokości i wszystkie na dużych. Elementy wypełniają kolumny wiersz po wierszu, więc pięć elementów w siatce z trzema kolumnami daje jeden pełny wiersz i drugi z dwoma:

```yaml
- type: grid
  columns: 3
  children:
    - {type: field, field: length}
    - {type: field, field: width}
    - {type: field, field: height}
```

Karty i akordeony przyjmują listę grup z etykietami:

```yaml
views:
  detail:
    type: tabs
    tabs:
      - label: Overview
        children:
          - {type: field, field: title}
      - label: Logistics
        children:
          - type: accordion
            sections:
              - label: Stock
                children:
                  - {type: field, field: stock_on_hand}
```

`field` przyjmuje atrybuty skalarne i plikowe. `relationship_list` przyjmuje atrybuty relacji. Odwołanie do atrybutu, którego schemat nie ma, lub do atrybutu niewłaściwego rodzaju kończy się błędem walidacji.

Układ szczegółów steruje zarówno wyświetlaniem, jak i edycją. Na stronie rekordu każde pole, które użytkownik może zmienić, jest edytowalną kontrolką w swoim miejscu układu; pola tylko do odczytu, pola zablokowane przez status rekordu i pola zarządzane w kontekście domyślnym pokazują samą wartość. Edytowalne atrybuty pominięte w układzie pojawiają się pod nim w sekcji **Pozostałe atrybuty**, więc wymagany atrybut jest zawsze dostępny. Formularz tworzenia korzysta z tego samego układu.

### Jednostki po liczbach

Liczba często potrzebuje jednostki zapisanej w innym rekordzie. Ilość w pozycji magazynowej jest wyrażona w jednostce jej przelicznika jednostek, a bez przelicznika w jednostce podstawowej towaru. Dodaj `suffix` do bloku `field` z atrybutem `number` lub `integer`, także stanem, aby pokazać tę jednostkę po wartości:

```yaml
views:
  detail:
    type: stack
    children:
      - {type: field, field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {type: field, field: base_quantity, suffix: [item.base_unit.code]}
```

`suffix` wymienia od jednej do czterech ścieżek w tej samej składni co kolumny tabeli: atrybut skalarny rekordu albo do trzech relacji z `cardinality: one`, po których następuje atrybut skalarny powiązanego rekordu. Pokazywana jest pierwsza ścieżka, która ma wartość: po wartości na stronie rekordu, na końcu pola liczbowego podczas edycji oraz po każdej wartości w kolumnie tabeli z własnym `suffix` (zobacz [Tabela Przeglądarki rekordów](#tabela-przeglądarki-rekordów)).

- Jednostka jest odczytywana przy każdym wyświetleniu rekordu i nigdy nie jest zapisywana, więc zmiana nazwy jednostki zmienia ją we wszystkich rekordach, które ją pokazują.
- Każda relacja i sama jednostka są odczytywane w kontekście, w którym wyświetlany jest rekord, z dziedziczeniem z kontekstów nadrzędnych jak inne wartości.
- Czytelnik widzi jednostkę tylko wtedy, gdy może odczytać każdy rekord na jej ścieżce. Ścieżka pusta lub niedostępna dla czytelnika ustępuje następnej; gdy żadna nie ma wartości, liczba jest pokazywana bez jednostki.
- Gdy zmienisz relację, od której zaczyna się ścieżka, na przykład przelicznik jednostek, formularz pokaże nową jednostkę jeszcze przed zapisem.

Zapis sprawdza każdą ścieżkę względem opublikowanych schematów, do których prowadzi.

## Nagłówek rekordu

Aby nadać stronie szczegółów właściwy tytuł, umieść pola w `stack` z komponentem `attricat.record_heading`. Jego pierwszy element podrzędny musi być polem skalarnym i staje się nagłówkiem strony. Kolejne elementy, tekst lub pola skalarne, tworzą podtytuł.

```yaml
views:
  detail:
    type: stack
    children:
      - type: stack
        component: {id: attricat.record_heading, version: 1}
        children:
          - {type: field, field: title}
          - {type: field, field: sku}
```

Jeśli pole tytułu jest puste, wyświetlany jest identyfikator rekordu. Nagłówek jest usuwany z treści strony, aby nie pojawiał się dwa razy. Nagłówek tylko wyświetla wartości, dlatego jego edytowalne pola są dostępne do edycji jako pierwsze, nad resztą układu.

## Pokazywanie powiązań przychodzących

`incoming_relationship_list` pokazuje rekordy wskazujące na bieżący, np. produkty w kategorii. To link otwierający Przeglądarkę rekordów w nowej karcie, przefiltrowaną do tych rekordów. Przeglądarka przeszukuje jeden schemat naraz, więc lista z kilkoma `relationships` pokazuje osobny link dla każdego wpisu, nazwany schematem źródłowym.

```yaml
- type: incoming_relationship_list
  label: Products in this category
  page_size: 10
  relationships:
    - {source_blueprint: product, field: categories}
```

`page_size` jest wymagane, ale łącze go nie używa.

Osoby, które mogą tworzyć rekordy, widzą też obok każdego linku przycisk **Utwórz:** z nazwą schematu źródłowego. Jego formularz otwiera się z `field` ustawionym już na bieżący rekord. Przycisku nie ma, gdy taki rekord nie może od początku wskazywać na bieżący:

- schemat źródłowy nie ma nic do wypełnienia, np. stan magazynowy tworzony przez przyjęcia;
- jego rekordy są [częścią innego rekordu](/pl/reference/blueprint/#rekordy-składowe), np. pozycje przyjęcia, które dodaje się w tabeli pozycji przyjęcia;
- `field` ustawia [przesunięcie](/pl/reference/blueprint/#salda-i-przesunięcia), np. pozycja magazynowa pozycji przyjęcia, albo jest tylko do odczytu z innego powodu.

Aby ukryć pozostałe, dodaj `create: false` do jednego z jej `relationships` albo do listy, aby ukryć wszystkie. Przyciski **Nowy** ma tylko `display: links`, więc tabela nie może ustawiać `create: false`:

```yaml
- type: incoming_relationship_list
  label: Przesunięcia
  page_size: 10
  relationships:
    - {source_blueprint: receipt_line, field: stock_item, create: false}
    - {source_blueprint: stock_note, field: stock_item}
```

Aby pokazać i edytować rekordy, które są częścią bieżącego, np. pozycje zamówienia, umieść zamiast tego jego atrybut [`owned_records`](/pl/reference/blueprint/#rekordy-składowe) w bloku `field`. Jest on pokazywany jako edytowalna tabela, także w formularzu tworzenia; zobacz [Pozycje zlecenia](/pl/reference/blueprint/#pozycje-zlecenia). `incoming_relationship_list` z `display: table` i `editable: true` daje taką samą tabelę dla powiązań, które nie są rekordami składowymi. Pozostałe listy powiązań przychodzących są pomijane w formularzu tworzenia, bo przed zapisaniem rekordu nic go jeszcze nie wskazuje.

## Szybkie tworzenie

Formularz szybkiego tworzenia pyta tylko o to, czego potrzebuje nowy rekord. `quick_create` wymienia jego pola w kolejności:

```yaml
views:
  quick_create:
    type: quick_create
    fields: [name, email, company]
```

Wymień atrybuty, które ustawiają użytkownicy, także relacje. Formularz zawsze dodaje atrybuty wymagane przez `record_schema`, więc żadnego nie pominiesz przez pomyłkę. Bez tego widoku formularz pokazuje wymagane atrybuty, potem własne pola etykiety `dropdown_option`, a na końcu pełny układ szczegółów. Jeśli wartość [klucza unikalnego](/pl/reference/blueprint/#klucze-unikalne) ma już inny rekord, zapis to zgłasza i proponuje użycie tamtego rekordu. Reguły opisuje [`quick_create`](/pl/reference/blueprint/#quick_create).

## Tworzenie powiązanych rekordów

`linked_create` dodaje do menu **Akcje** na stronie rekordu pozycje, które tworzą rekord od razu powiązany z bieżącym, np. nowy kontakt ze strony firmy:

```yaml
# w schemacie firmy
views:
  linked_create:
    type: linked_create
    actions:
      - {source_blueprint: contact, field: company}
```

Akcja ma etykietę **Utwórz:** z nazwą schematu kontaktu, a jej formularz otwiera się z `company` ustawionym na tę firmę. `field` musi być relacją schematu źródłowego wskazującą ten schemat, i to taką, którą przyjmuje formularz nowego rekordu: której nie ustawia przesunięcie i która nie jest tylko do odczytu. Akcja dla rekordów, które są częścią innego rekordu, np. pozycji zamówienia, nie jest pokazywana, bo dodaje się je u ich właściciela. Nie jest też pokazywana akcja, którą lista `incoming_relationship_list` w układzie szczegółów już oferuje jako własny przycisk **Utwórz:**. Aby akcja była obok tworzonych przez nią rekordów, użyj takiej listy. Zobacz [`linked_create`](/pl/reference/blueprint/#linked_create).

## Hierarchie

`attricat.relationship_hierarchy` pokazuje łańcuchy przodków jako ścieżkę nawigacyjną, rozstrzygniętą w wybranym kontekście.

W relacji odwołującej się do własnego schematu, takiej jak `category.parent`, pokazuje przodków bieżącego rekordu:

```yaml
- type: relationship_list
  field: parent
  component: {id: attricat.relationship_hierarchy, version: 1}
```

W relacji do innego schematu ustaw `parent_field` na pole celu odwołujące się do jego własnego schematu. Na produkcie pokazuje to pełną ścieżkę każdej powiązanej kategorii, np. *Apparel › Shirts › Linen*:

```yaml
- type: relationship_list
  field: categories
  component:
    id: attricat.relationship_hierarchy
    version: 1
    props: {parent_field: parent}
```

## Tabela Przeglądarki rekordów

```yaml
views:
  table:
    type: table
    columns:
      - {field: title, label: Product}
      - {field: family.product_type.name, label: Product type}
```

Kolumna to lokalny atrybut skalarny, lokalna relacja albo ścieżka przez maksymalnie trzy relacje, zakończona atrybutem skalarnym. Kolumna relacji pokazuje etykiety rekordów, z którymi wiersz jest powiązany, najwyżej pięć, niezależnie od tego, do którego ze schematów docelowych relacji należą; nie można jej sortować. Każdy krok jest rozstrzygany według wersji schematu powiązanego rekordu. Jeśli starszy powiązany rekord nie ma danego atrybutu, komórka jest pusta. Ścieżka o wielu wartościach może pokazać kilka wartości w jednej komórce.

Ścieżka może przechodzić przez relację do kilku schematów. Powiedzmy, że `item` rekordu stanu magazynowego to produkt albo materiał. Kolumna `item.unit` jest poprawna, jeśli co najmniej jeden z nich ma `unit`, a każdy schemat, który go ma, deklaruje ten sam typ wartości. Wspólne atrybuty zadeklarowane raz w mixinie pozostają zgodne. Wiersz, którego pozycja nie ma tego atrybutu, ma pustą komórkę i przy sortowaniu trafia za wiersze z wartością. Schematu nie można zapisać, jeśli jego ścieżka trafia na ten sam atrybut z różnymi typami wartości.

Kolumny można sortować, gdy prowadzą do wartości skalarnej, a każda relacja na ścieżce ma `cardinality: one`.

### Linki do powiązanych rekordów

Dodaj `link: true` do kolumny relacji lub ścieżki przez relacje, aby jej wartości stały się linkami. Każda etykieta w kolumnie relacji otwiera rekord, który wskazuje, a każda wartość ścieżki otwiera rekord, z którego została odczytana. W `category.name` jest to kategoria:

```yaml
views:
  table:
    type: table
    columns:
      - {field: title, label: Product}
      - {field: category.name, label: Category, link: true}
```

`link` nie jest dozwolone w lokalnej kolumnie skalarnej ani plikowej, która nie ma innego rekordu do otwarcia, ani razem z `renderer`.

### Jednostki w kolumnach tabeli

Kolumna `number` lub `integer` także może mieć `suffix` z takimi samymi ścieżkami jak [pole](#jednostki-po-liczbach). Po każdej wartości w kolumnie pokazywana jest wartość pierwszej ścieżki:

```yaml
views:
  table:
    type: table
    columns:
      - {field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
```

Kolumna ścieżki przez relacje z `suffix`, na przykład `item.weight`, musi kończyć się liczbą.

Stąd jednostki bierze też edytowalna tabela pozycji na stronie innego rekordu, czyli pole `owned_records` albo `incoming_relationship_list` z `display: table`: każda kolumna liczbowa pokazuje jednostkę, którą ten widok tabeli deklaruje dla tego samego pola, niezależnie od kolejności kolumn. Deklaruj więc jednostki w `views.table` blueprintu pozycji, a nie na liście. Podczas edycji jednostka jest na końcu pola w komórce, a gdy zmienisz przelicznik jednostek pozycji, pokazuje jednostkę nowego przelicznika jeszcze przed zapisem. Pole, któremu ten widok tabeli nie nadaje `suffix`, nie ma jednostki w takich tabelach.

### Miniatury obrazów

`attricat.table_image` pokazuje miniaturę dla atrybutu z jednym obrazem. Atrybut musi mieć `value_type: file`, `cardinality: one` (domyślnie) i `image_only: true`. Kolumna takiego atrybutu pokazuje miniaturę także bez `renderer`; wskazanie go zapisuje ten wybór wprost. Pozostałe kolumny plików pokazują, ile plików ma rekord.

```yaml
views:
  table:
    type: table
    columns:
      - field: main_photo
        label: Image
        renderer: {id: attricat.table_image, version: 1}
```

### Renderery komórek z rozszerzeń

Włączone rozszerzenie może deklarować komórki tabeli, np. kwotę ze stałą liczbą miejsc po przecinku i jednostką. Odwołaj się do komórki przez identyfikator i wersję, a jej opcje przekaż w `props`:

```yaml
views:
  table:
    type: table
    columns:
      - field: price
        renderer:
          id: example.amount
          version: 1
          props: {precision: 2, unit: USD}
```

Komórka musi być zadeklarowana przez włączone rozszerzenie dla typu wartości kolumny, a każda właściwość musi pasować do zadeklarowanego typu i granic. Attricat rysuje komórkę sam; zobacz [Komórki tabeli](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/manifest.md#table-cells).

### Edytory atrybutów z rozszerzeń

Na stronie rekordu pole w widoku `detail` może zamiast domyślnej kontrolki używać kontrolki z włączonego rozszerzenia, np. pola formuły podpowiadającego nazwy atrybutów. Wskaż edytor przez identyfikator i wersję, a jego opcje przekaż w `props`:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: discount_formula
        editor: {extension_id: acme.formulas, id: formula, version: 1, props: {rows: 2}}
```

Edytor musi być zadeklarowany przez włączone rozszerzenie dla typu wartości pola, a każda właściwość musi pasować do zadeklarowanego typu i granic. Pole zachowuje swoją etykietę, pomoc, walidację i zapisywanie: nadal zapisuje się po opuszczeniu pola lub naciśnięciu Enter, a Escape przywraca zapisaną wartość. Gdy rozszerzenie jest wyłączone albo nie działa, pole pokazuje domyślną kontrolkę. Edytory działają tylko na stronie rekordu, nigdy w tabelach Przeglądarki rekordów.

## Panel przeglądania w Przeglądarce rekordów

Panel **Przeglądaj według** obok wyników **Przeglądarki rekordów** wyświetla cele jednej relacji. Schemat z własną [hierarchią](#hierarchie) wyświetla zamiast tego własne drzewo, pod nazwą schematu. Domyślnie panel otwiera się dla tego drzewa, a w przeciwnym razie dla pierwszej relacji, której schemat docelowy ma hierarchię. Aby wybrać atrybut, wskaż go w `views.explorer`:

```yaml
views:
  explorer:
    type: explorer
    browse_by: brand
```

Atrybut musi być relacją z jednym schematem docelowym. Jeśli schemat docelowy nie ma hierarchii, cele są wyświetlane jako płaska lista. Ustaw `browse_by: false`, aby panel pozostawał zamknięty, dopóki ktoś go nie otworzy. Użytkownicy nadal mogą wybrać inny atrybut lub ukryć panel; ich wybór ma pierwszeństwo w ich przeglądarce.

Aby przeglądać według schematu oddalonego o kilka relacji, wskaż ścieżkę złożoną z maksymalnie trzech relacji rozdzielonych kropkami. W przypadku pojazdu powiązanego z modelem, który jest powiązany z marką, panel wyświetli marki i policzy pojazdy każdej z nich:

```yaml
views:
  explorer:
    type: explorer
    browse_by: model.brand
```

Każda relacja na ścieżce musi mieć jeden schemat docelowy i `cardinality: one`. Jeśli ostatni schemat docelowy ma hierarchię, panel wyświetla jego drzewo. Lista **Przeglądaj według** w panelu również proponuje takie ścieżki, po relacjach bezpośrednich, z etykietami w rodzaju „Model → Marka”.

## Ukrywanie schematu w Przeglądarce rekordów

Niektóre schematy mają sens tylko wewnątrz innego rekordu, na przykład pozycje zamówienia, które edytuje się w tabeli zamówienia. Aby nie pokazywać takiego schematu na liście schematów **Przeglądarki rekordów**, ustaw `listed: false` w `views.explorer`:

```yaml
views:
  explorer:
    type: explorer
    listed: false
```

Schemat znika wtedy z listy schematów **Przeglądarki rekordów**, z przeglądu **Wszystkie schematy**, dopóki ktoś nie wpisze zapytania wyszukiwania, oraz z wyboru schematu w formularzu nowego rekordu. Jego rekordy pozostają dostępne w pozostałych miejscach:

- **Pokaż wszystkie schematy** na końcu listy w **Przeglądarce rekordów** odsłania ukryte schematy do końca wizyty;
- zapytanie wyszukiwania w widoku **Wszystkie schematy** nadal zwraca ich rekordy;
- odnośniki, zapisane wyszukiwania, pola relacji, strona rekordu, API, CLI i agent działają jak dotąd.

`listed: false` nie służy do kontroli dostępu: o tym, kto może odczytywać i zmieniać rekordy, nadal decydują [uprawnienia](/pl/reference/permissions/).

## Kontrolki pól

Atrybut `string` jest domyślnie zwykłym tekstem, a atrybut `integer` liczbą. Aby pokazać tekst jako kolor, adres e-mail, URL, numer telefonu lub Markdown albo liczbę całkowitą jako ocenę w gwiazdkach, wskaż komponent wyświetlania w polu szczegółów (lub kolumnie tabeli). Tam, gdzie pole jest edytowalne, aplikacja internetowa używa kontrolki powiązanej z tym komponentem wyświetlania:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: website
        component: {id: attricat.url_display, version: 1}
      - type: field
        field: description
        component: {id: attricat.markdown_display, version: 1}
  table:
    type: table
    columns:
      - field: website
        renderer: {id: attricat.url_display, version: 1}
```

| Kontrolka | Komponenty | Działanie |
| --- | --- | --- |
| Kolor | `attricat.color_display` | Sześciocyfrowy kod szesnastkowy (`#RRGGBB`), wybierany w próbniku kolorów; przycisk edycji obok otwiera pole do wpisania dokładnej wartości. Wyświetlany jako próbka obok tekstu, który po kliknięciu kopiuje wartość. |
| E-mail | `attricat.email_display` | Jeden zwykły adres ASCII, np. `name+tag@example.com`. Wyświetlany jako link `mailto:`. |
| URL | `attricat.url_display` | Tylko bezwzględne adresy `http://` lub `https://`. Linki otwierają się w nowej karcie. |
| Telefon | `attricat.phone_display` | Zapisywany tak, jak go wpisano. Numery zaczynające się od `+` i numeru kierunkowego kraju stają się linkami `tel:`; numer wewnętrzny można poprzedzić `ext.` lub `x`. |
| Markdown | `attricat.markdown_display` | CommonMark z kartami **Edytuj** i **Podgląd**. Na stronie rekordu ustawiona wartość jest pokazywana sformatowana, dopóki nie zdecydujesz się jej edytować. Surowy HTML jest pomijany, obrazy pokazują tekst alternatywny, a linki są ograniczone do HTTP(S), `mailto:`, ścieżek względnych i fragmentów. Tekst jest zapisywany dokładnie tak, jak go wpisano, łącznie z białymi znakami. Niedostępny w kolumnach tabeli. |
| Ocena w gwiazdkach | `attricat.star_rating_display` | Dla atrybutów `integer`: liczba całkowita od 0 do 10, pokazywana jako dziesięć gwiazdek z liczbą obok. Kliknij gwiazdkę, aby ustawić tyle gwiazdek; kliknij ponownie ostatnią wypełnioną gwiazdkę, aby ustawić 0. Ocena opcjonalna ma przycisk, który ją czyści. |

Wartości, które nie pasują do kontrolki, np. starsze dane, nadal są widoczne jako zwykły tekst bez linku, próbki i gwiazdek. Pola bez komponentu korzystają ze standardowego edytora dla swojego typu wartości.

Kontrolki edycji walidują wartości tylko w aplikacji internetowej. Aby odrzucać błędne wartości również z API, CLI i importów, dodaj `value_schema` lub `record_schema`; zobacz [Walidacja](/pl/builders/validation/).

## Komponenty

Bloki `field`, `relationship_list`, `incoming_relationship_list`, `stack` i `table` mogą wskazać komponent przez `component: {id, version, props}`; blok `grid`, `section`, `tabs`, `accordion`, `heading`, `text` lub `divider`, który go wskazuje, jest odrzucany. Identyfikator i wersja muszą odpowiadać zarejestrowanemu komponentowi, komponent musi obsługiwać dany blok i typ wartości, a `props` może zawierać tylko zadeklarowane przez niego opcje. Wbudowane komponenty są wymienione w [dokumentacji schematu](/pl/reference/blueprint/#odwołania-do-komponentów).

## Rozszerzenia na stronach rekordów i w Przeglądarce rekordów

Karty rekordu, akcje rekordu, asystenci formularza i akcje Przeglądarki rekordów z rozszerzeń pojawiają się tylko w schematach, które je wymieniają. Wymień je w `extensions` widoku `detail` (strony rekordów i formularz rekordu) lub `table` (akcje wiersza, zaznaczenia i paska narzędzi Przeglądarki rekordów), w wybranej kolejności:

```yaml
views:
  detail:
    type: stack
    extensions: [acme.stock/recalculate, acme.invoicing/issue-invoice, acme.stock/history]
  table:
    type: table
    extensions: [acme.stock/recalculate-selected]
```

- Każdy wpis ma postać `<extension-id>/<contribution-id>`, najwyżej 32 na widok. Dokumentacja rozszerzenia podaje jego kontrybucje i widok, do którego należy każda z nich.
- Bez `children` lub `columns` widok zachowuje domyślny układ rekordu lub domyślne kolumny Przeglądarki rekordów i tylko rozmieszcza rozszerzenia.
- Kolejność decyduje o tym, które akcje rekordu są widoczne przed **Więcej**, oraz o kolejności kart i asystentów formularza.
- Wpisy dla rozszerzeń, które nie są zainstalowane lub włączone, są ignorowane do czasu ich włączenia, więc możesz wymienić rozszerzenie przed jego instalacją. Edytor definicji ostrzega o wpisie należącym do drugiego widoku.
- Lista należy do wersji schematu. Rekordy korzystają z wersji, na której są, a Attricat odrzuca akcję rozszerzenia dla rekordów, których wersja jej nie wymienia.

Karty rekordu dodane przez rozszerzenia dzielą na stronie rekordu jedną kartę **Rozszerzenia**, z podkartą dla każdej z nich. `record_tabs` w widoku `detail` może uczynić kartę rozszerzenia głównym widokiem rekordu:

```yaml
views:
  detail:
    type: stack
    extensions: [acme.stock/history, acme.pricing/prices]
    record_tabs:
      default: acme.stock/history
      label: Stany
      data: hidden
```

- `default` wskazuje jeden z wpisów `extensions` widoku. Karta rozszerzeń jest pierwsza, a strona rekordu otwiera się na tej podkarcie, chyba że link prosi o inną kartę.
- `label` zmienia nazwę karty rozszerzeń. Może używać odwołań do leksykonu.
- `data: hidden` pomija kartę **Dane**, a z nią edycję na stronie rekordu; zamiast tego edycję może oferować karta rozszerzenia. Wybór kontekstu i akcje rekordu pozostają nad kartami. Wymaga `default`.
- Dopóki karta `default` jest niedostępna, na przykład dlatego, że jej rozszerzenie nie jest włączone, strona rekordu otwiera się jak zwykle na danych, nawet z `data: hidden`.
