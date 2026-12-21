---
title: Tworzenie schematu
description: Zbuduj schemat od pustego pliku do opublikowanej wersji z relacjami, widokami, walidacją i mixinem.
---

Schemat to dokument YAML opisujący jeden rodzaj rekordu katalogu: jego atrybuty, ich zachowanie w kontekstach, sposób walidacji i układ w aplikacji internetowej. Ten przewodnik krok po kroku buduje mały katalog produktów. Każdy użyty tu klucz jest opisany w [dokumentacji YAML schematu](/pl/reference/blueprint/).

## Gdzie pisać schematy

Schematy możesz pisać w dwóch miejscach:

- W aplikacji internetowej, w **Zarządzanie → Schematy → Nowy schemat**. Zobacz [Edytor w aplikacji internetowej](#edytor-w-aplikacji-internetowej).
- W dowolnym edytorze tekstu, a następnie przesłać je przez CLI:

  ```sh
  acli blueprint validate --file product.yaml
  acli blueprint create --file product.yaml
  ```

  `validate` uruchamia wszystkie kontrole wykonywane przy zapisie, niczego nie zapisując. Dodaj `--blueprint-id <id>`, aby sprawdzić plik jako następną wersję tego schematu.

Obie drogi zapisują YAML dokładnie w takiej postaci, w jakiej go napisano. Dobrze sprawdza się trzymanie plików schematów w systemie kontroli wersji obok kodu integracji; CLI wysyła je bez zmian. Schematy zmienione w aplikacji internetowej wracają do plików przez `acli blueprint pull`; zobacz [Schematy w repozytorium](#schematy-w-repozytorium).

Do tworzenia szkiców potrzebujesz uprawnienia `blueprints.write`, a do ich publikowania `blueprints.publish`.

### Edytor wizualny

Edytor schematów otwiera się w trybie **Wizualny**, w którym schemat edytuje się w formularzach zamiast w YAML. Przyciskami nad edytorem możesz w każdej chwili przełączyć się na **YAML**; edytor zapamiętuje ten wybór.

- **Schemat** ustawia nazwę, opis i, w nowym schemacie, kod. Gdy nadajesz nazwę nowemu schematowi, jego kod podąża za nią, dopóki go nie zmienisz.
- Schemat rekordu ma pod spodem dwie karty: **Atrybuty** i **Widoki**. Edytor zapamiętuje ostatnio wybraną kartę i widok.
- **Atrybuty** wymieniają, co przechowuje każdy rekord, w kolejności pól formularza rekordu. **Dodaj atrybut** pyta o etykietę i typ, na przykład Tekst, Wybór z listy, Liczba, Data, Powiązanie z rekordami, Plik, Zdjęcie, Galeria albo Użytkownik lub zespół. **Zdjęcie** przechowuje jeden obraz, a **Galeria** kilka obrazów w ustalonej przez Ciebie kolejności; oba przyjmują tylko obrazy, dla których powstają miniatury. Kod podąża za etykietą, dopóki go nie zmienisz. Zaznacz **Wymagany**, aby każdy rekord musiał mieć wartość.
- Rozwiń atrybut, aby zmienić jego etykietę, tekst pomocy i typ oraz ustawienia tego typu: limity długości i format tekstu, zakres liczb, opcje wyboru, schematy, z którymi łączy powiązanie, i liczbę powiązanych rekordów, to, czy plik przechowuje kilka plików i przyjmuje tylko obrazy, albo to, czy można wybrać użytkowników lub zespoły. Zaznaczenie obu ustawień pliku zmienia go w galerię, a zmiana typu między Plikiem, Zdjęciem i Galerią zachowuje pozostałe ustawienia przesyłania, na przykład dozwolone rozszerzenia. Możesz też ustawić wartość domyślną lub zablokować edycję w aplikacji internetowej.
- Atrybutu pobranego z mixinu nie można tu zmienić. Listy pokazują go pod etykietą z dołączonej wersji mixinu; po rozwinięciu pokazuje etykietę, kod i typ z tej wersji, a **Zdefiniowany w** prowadzi do niego na stronie mixinu.
- Przeciągnij atrybut za uchwyt albo użyj **Przenieś w górę** i **Przenieś w dół** w jego menu, aby zmienić kolejność pól formularza. **Usuń** usuwa go także z widoków i pól wymaganych; sprawdzenie wskaże każde inne odwołanie, na przykład w regułach lub kluczach unikalnych.
- **Więcej ustawień** wymienia to, co edytor wizualny zostawia w YAML, na przykład reguły, statusy i przesunięcia. Zachowuje je bez zmian, razem z komentarzami.
- **Widoki** pokazują jeden [widok](/pl/builders/views/) naraz; wybierz go z listy **Widok**, która mówi, które widoki schemat konfiguruje, a które korzystają z ustawień domyślnych aplikacji:
  - **Etykieta w selektorze** i **Tytuł strony** wymieniają pola, które nazywają rekord, oraz separator między nimi.
  - **Strona rekordu** układa stronę rekordu, jego podgląd i formularz tworzenia jako drzewo bloków. **Utwórz układ** zaczyna od nagłówka z polami etykiety w selektorze i wszystkich pozostałych atrybutów pod nim. **Dodaj** wstawia na końcu listy pole, sekcję, kolumny, karty, akordeon, nagłówek, tekst lub separator; menu bloku przenosi go w górę lub w dół, do kontenera powyżej, poza jego kontener albo w dowolne miejsce przez **Przenieś do…**, umieszcza go w nowym kontenerze, wyjmuje bloki z kontenera lub usuwa blok. **Rekordy wskazujące na ten rekord** dodaje listę rekordów innego schematu, które wskazują na ten rekord: wybierz ten schemat, a potem jego relację z tym schematem. Zaznacz blok, aby go skonfigurować: liczbę kolumn, treść nagłówka lub tekstu, sposób wyświetlania pola tekstowego (jako kolor, adres e-mail, adres internetowy, numer telefonu lub Markdown) to, czy stos jest nagłówkiem rekordu, albo relacje, które pokazuje lista rekordów wskazujących na ten rekord. Taka lista pokazuje linki do przeglądarki rekordów, każdy z przyciskiem **Nowy** lub bez niego, albo tabelę swojej jedynej relacji z liczbą wierszy na stronie, kolumnami i możliwością edycji wierszy. **Poza stroną** wymienia atrybuty pominięte w układzie; wybierz atrybut, aby dodać go na końcu. Nowy atrybut także trafia na koniec układu.
  - **Tabela przeglądarki rekordów** wymienia kolumny wyników. Dodaj atrybut albo wpisz ścieżkę przez relacje, na przykład `category.name`; nadaj kolumnie własną etykietę, zamień wartości relacji w linki albo pokaż obraz jako miniaturę.
  - **Przeglądarka rekordów** wybiera relację, którą pokazuje panel **Przeglądaj według**, albo zostawia go zamkniętym, oraz to, czy przeglądarka rekordów pokazuje schemat na liście.
  - **Szybkie tworzenie** wymienia pola formularza szybkiego tworzenia.
  - **Tworzenie powiązanych rekordów** wymienia akcje **Nowy …** na stronie rekordu: wybierz inny schemat i jego relację z tym schematem.
  - Przeciągnij pole, kolumnę lub akcję za uchwyt w obrębie listy, a blok strony rekordu w dowolne miejsce układu albo użyj **Przenieś w górę** i **Przenieś w dół** w menu. Usunięcie ostatniej pozycji tytułu strony, formularza szybkiego tworzenia lub tabeli przeglądarki rekordów albo **Usuń widok** przywraca ustawienia domyślne aplikacji.
  - Wybrany widok pokazuje się w podglądzie, a przycisk obok kart widoków w podglądzie otwiera tutaj pokazany widok. Zaznaczenie bloku strony rekordu pokazuje jego pole w podglądzie, a kliknięcie pola w podglądzie zaznacza jego blok. Ustawienia, których formularze nie obejmują, na przykład `suffix` kolumny lub pola, są oznaczone **Zobacz w YAML**; wybierz to oznaczenie, aby otworzyć YAML w tym miejscu. **Zobacz w YAML** jest też w menu każdego atrybutu, bloku i pozycji listy.

Każda zmiana w edytorze wizualnym zmienia tylko potrzebne wiersze YAML, więc komentarze i formatowanie zostają. Podgląd, sprawdzenie przed zapisem i **Przejrzyj zmiany** działają tak samo jak w edytorze YAML. Zapisany atrybut zachowuje swój kod, bo rekordy zapisują pod nim wartości.

### Edytor w aplikacji internetowej

Edytor schematów i edytor [atrybutów wielokrotnego użytku](/pl/builders/modeling/#wielokrotne-użycie-atrybutów) działają tak samo:

- **Przykłady** rozpoczyna nową definicję od poprawnego szablonu.
- **Wstaw** dodaje gotowy fragment, na przykład atrybut statusu, widok tabeli lub klucz unikalny, z polami do uzupełnienia. Klawisz Tab przechodzi między nimi. Fragmenty, które powieliłyby coś już zdefiniowanego, są wyszarzone.
- Podczas pisania edytor podpowiada klucze i wartości. Po najechaniu na klucz lub wartość wyjaśnia je, także wewnątrz JSON-a w `record_schema` i `value_schema`: słowa kluczowe JSON Schema, kontrole rekordu i ich predykaty, opcje i przejścia statusu. Błędy względem formatu są podkreślane na bieżąco.
- Chwilę po tym, jak przestaniesz pisać, edytor uruchamia wszystkie kontrole wykonywane przy zapisie, niczego nie zapisując. Status nad edytorem pokazuje **Gotowe do zapisu** albo numer wiersza z problemem, który jest też podkreślony.
- **Podgląd** pokazuje ostatnią wersję, która przeszła kontrole. Dla schematu pokazuje każdy widok i edytowalny przykładowy rekord, ułożony tak jak strona rekordu (jego karta **Edycja** zastępuje widok Strona rekordu), a dla atrybutu wielokrotnego użytku jego pole. Przykładowe wartości są sprawdzane względem `value_schema` atrybutu i `record_schema` schematu i nigdy nie są zapisywane.
- **Podgląd z rekordem…** nad kartami widoków wypełnia podgląd istniejącym rekordem schematu, wybranym w selektorze Przeglądarki rekordów: przykładowy rekord startuje od jego wartości, a jego relacje, pliki, listy relacji i tabele powiązanych rekordów są pokazane takie, jakie są. Obok wybierasz kontekst, z którego widać wartości. Pole, którego typ zmieniła edytowana wersja, zostaje puste i jest wymienione. Nic nie jest zapisywane w rekordzie, a jego powiązanych rekordów nie można z podglądu dodawać ani zmieniać. Schemat, który nigdy nie był opublikowany, nie ma rekordów do wyboru.
- W podglądzie schematu szczegóły pola (ikona typu przed jego etykietą) zawierają **Pokaż w definicji**, co zaznacza kod atrybutu w edytorze; przycisk obok kart widoków robi to samo dla pokazanego widoku. Kliknięcie etykiety pola działa tak samo i zaznacza pole, także w edytorze wizualnym; ponowne kliknięcie etykiety usuwa zaznaczenie. Kliknięcie w wartość pola tylko edytuje przykład. Przycisk ⓘ obok kart widoków wyłącza lub włącza szczegóły pól, aby pokazać stronę tak, jak widzi ją użytkownik; pole z problemem zachowuje swoje. W drugą stronę: gdy kursor trafi do atrybutu lub widoku, podgląd go pokazuje i wyróżnia.
- **Przejdź do…** (Ctrl+Shift+O lub Command+Shift+O) wyświetla sekcje, atrybuty i widoki definicji; wpisz fragment nazwy i naciśnij Enter, aby tam przejść.
- Gdy kursor stoi na kodzie atrybutu lub aliasie mixinu, wszystkie jego użycia są wyróżnione. Shift+F12 je wyświetla, a F2 zmienia nazwę wszędzie naraz. Dotyczy to także kodów w `record_schema` (słowa kluczowe `required`, `properties` i `dependent…` oraz predykaty `x-attricat-checks`) i w warunkach przejść statusu, gdzie najechanie wyjaśnia kod, a Ctrl+kliknięcie (Command+kliknięcie) przechodzi do jego deklaracji. Nowa wersja nie może zmienić kodów, pod którymi rekordy już przechowują wartości; zamiast tego dodaj nowy atrybut.
- Przeciągnij separator między edytorem a **Podglądem**, aby zmienić ich szerokość, albo wybierz **Ukryj podgląd**, aby edytor zajął całą szerokość. Każdy edytor definicji zapamiętuje szerokość i otwiera się z widocznym podglądem.
- Gdy edytor oznacza błędy, przycisk nad nim je zlicza; każde kliknięcie (lub F8) pokazuje następny razem z wyjaśnieniem.
- Podczas tworzenia nowej wersji schematu **Przejrzyj zmiany** porównuje Twoje zmiany z wersją, od której zaczęto, i przed zapisem wymienia dodawane i usuwane atrybuty.
- Naciśnij Ctrl+S (Command+S na Macu), aby zapisać.

### Schematy w repozytorium

API przechowuje każdą definicję dokładnie w takiej postaci, w jakiej ją zapisano, w dowolnym edytorze. Aby trzymać schematy edytowane w aplikacji internetowej w systemie kontroli wersji, pobierz je do repozytorium i zatwierdź wynik:

```sh
acli blueprint pull --dir blueprints
git diff blueprints/
```

Każdy schemat trafia do `<dir>/<code>.yaml`. Dodaj `--include-drafts`, aby pobrać także nieopublikowane szkice, albo `--check` w zadaniu cyklicznym, aby zakończyć się błędem, gdy aplikacja internetowa ma niezatwierdzone zmiany. Zobacz [dokumentację CLI](/pl/reference/cli/#schematy-w-repozytorium).

## Krok 1: najmniejszy poprawny schemat

```yaml
format_version: 1
code: category
name: Category
kind: record

attributes:
  - code: name
    value_type: string

views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
```

- `code` identyfikuje schemat przez cały czas jego istnienia. Wybierz go starannie; nie można go zmienić w kolejnych wersjach.
- `kind: record` oznacza, że można z niego tworzyć rekordy.
- Każdy schemat rekordu potrzebuje `views.dropdown_option`. Określa on, jak Attricat opisuje kategorię wszędzie tam, gdzie pojawia się ona na liście: w selektorach relacji, etykietach filtrów i wynikach wyszukiwania.

Zapisz to jako szkic. Szkic nie może jeszcze zawierać rekordów, a zapisanie w nim zmian tworzy nową wersję szkicu.

## Krok 2: opublikuj

Publikacja zamraża wersję. Od tej chwili nigdy się nie zmienia i można z niej tworzyć rekordy.

W aplikacji internetowej otwórz schemat i wybierz **Opublikuj**. Za pomocą CLI:

```sh
acli blueprint publish <blueprint-id> 1
```

Aby zmienić opublikowany schemat, utwórz nową wersję. Następna sekcja wyjaśnia, dlaczego to ważne.

## Krok 3: produkt z typowanymi atrybutami

```yaml
format_version: 1
code: product
name: Product
kind: record

attributes:
  - code: title
    value_type: string

  - code: sku
    value_type: string
    context_editable: default

  - code: price
    value_type: number
    value_schema: '{"type":"number","minimum":0}'

  - code: stock_on_hand
    value_type: integer
    default_value: 0

  - code: available
    value_type: boolean

  - code: available_on
    value_type: date

  - code: order_cutoff
    value_type: time

views:
  dropdown_option:
    type: dropdown_option
    fields: [title, sku]
    separator: ' / '
```

Kilka decyzji w tym pliku:

- `sku` ma `context_editable: default`. SKU jest wszędzie takie samo, więc można je edytować tylko w kontekście domyślnym. W każdym innym kontekście jest wyświetlane jako tylko do odczytu.
- `price` ma `value_schema`, który odrzuca liczby ujemne. Schemat to JSON zapisany w łańcuchu znaków YAML. Zobacz [Walidacja](/pl/builders/validation/).
- `stock_on_hand` w nowych rekordach zaczyna od `0` dzięki `default_value`.
- `order_cutoff` jest typu `time`: to godzina zegarowa wraz ze strefą czasową IANA, np. 09:30 w `Europe/Warsaw`.

## Krok 4: relacje

Powiąż każdy produkt z jego kategoriami i jedną marką:

```yaml
attributes:
  - code: categories
    value_type: relationship
    target_blueprint: category

  - code: brand
    value_type: relationship
    target_blueprint: brand
    cardinality: one
```

`target_blueprint` sprawia, że Attricat odrzuca powiązanie z czymkolwiek, co nie jest `category` (lub `brand`). `categories` pozwala na wiele celów; `brand` na jeden na produkt. Wiele produktów nadal może mieć tę samą markę. Jeśli cel musi należeć do dokładnie jednego źródła, ustaw także `target_cardinality: one`.

Schematy docelowe muszą istnieć, zanim opublikujesz schemat produktu.

Za pomocą relacji modeluje się w Attricat tagi, etykiety i taksonomie. [Modelowanie katalogu](/pl/builders/modeling/) wyjaśnia, dlaczego kategoria powinna być rekordem, a nie łańcuchem znaków.

## Krok 5: zachowanie w kontekstach

[Konteksty](/pl/guides/contexts/) pozwalają, by wartość różniła się zależnie od rynku, języka lub kanału. Każdy atrybut określa dwie rzeczy:

- `context_fallback`: co pokazuje kontekst bez własnej wartości. Domyślne `"default"` dziedziczy wartość z najbliższego kontekstu nadrzędnego, który ją ma. `"none"` nie pokazuje niczego.
- `context_editable`: gdzie można zapisać atrybut. Domyślne `"all"` pozwala na każdy kontekst. `"default"` pozwala tylko na kontekst główny.

```yaml
attributes:
  - code: description
    value_type: string
    # Inherit from the parent market when a channel has no description.
    context_fallback: default

  - code: promo_banner
    value_type: string
    # A banner shown in one channel must not leak into its children.
    context_fallback: none
```

## Krok 6: pliki

```yaml
attributes:
  - code: main_photo
    value_type: file
    allowed_mime_groups: [image]
    image_only: true
    max_bytes: 10485760

  - code: manuals
    value_type: file
    cardinality: many
    allowed_extensions: [pdf]
```

Atrybut plikowy domyślnie przechowuje jeden plik; `cardinality: many` zamienia go w uporządkowaną listę. Zasady są sprawdzane przy każdym przesłaniu: sygnatura zawartości pliku, typ MIME, rozszerzenie i rozmiar. Dla obrazów w tle generowane są warianty WebP `thumbnail` i `display`.

## Krok 7: układ

Bez widoków aplikacja internetowa pokazuje atrybuty w kolejności deklaracji. Dodaj widoki, gdy chcesz mieć karty, siatki lub dopracowaną tabelę w **Przeglądarce rekordów**.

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
      - type: tabs
        tabs:
          - label: Overview
            children:
              - type: grid
                children:
                  - {type: field, field: price}
                  - {type: field, field: stock_on_hand}
              - {type: relationship_list, field: categories}
          - label: Media
            children:
              - {type: field, field: main_photo}
  table:
    type: table
    columns:
      - field: main_photo
        label: Image
        renderer: {id: attricat.table_image, version: 1}
      - {field: title}
      - {field: brand.name, label: Brand}
      - {field: price}
```

Stos `attricat.record_heading` zamienia swoje pierwsze pole w tytuł strony, a pozostałe w podtytuł. Kolumna tabeli `brand.name` podąża za relacją `brand` i pokazuje `name` marki. Ponieważ `brand` ma `cardinality: one`, tę kolumnę można też sortować.

[Widoki i układy](/pl/builders/views/) opisują wszystkie bloki i komponenty.

## Krok 8: walidacja wielu pól

`value_schema` sprawdza jedną wartość. `record_schema` sprawdza cały rekord, więc może wyrażać reguły typu „produkt w promocji wymaga ceny promocyjnej”. Ten przykład zakłada, że schemat ma też atrybut logiczny `on_sale` i liczbowy `sale_price`:

```yaml
record_schema: |
  {
    "type": "object",
    "required": ["title", "sku"],
    "if": { "properties": { "on_sale": { "const": true } }, "required": ["on_sale"] },
    "then": { "required": ["sale_price"] }
  }
```

Umieść `record_schema` razem z pozostałymi kluczami najwyższego poziomu, z tym samym wcięciem co `attributes`. Wcięty pod atrybutem należałby do tego atrybutu.

Attricat sprawdza schemat w każdym kontekście po każdej zmianie. Zapis, który pozostawiłby którykolwiek kontekst w niepoprawnym stanie, zostaje odrzucony z `422 record_schema_mismatch` i nic nie jest zapisywane.

JSON Schema nie potrafi porównać dwóch atrybutów. Dla reguł w rodzaju „cena promocyjna musi być niższa od ceny” dodaj do tego samego schematu nazwaną kontrolę w `x-attricat-checks`:

```yaml
record_schema: |
  {
    "type": "object",
    "required": ["title", "sku"],
    "x-attricat-checks": [
      { "code": "sale-below-price", "message": "The sale price must be lower than the price",
        "predicate": { "type": "compare", "attribute_code": "sale_price", "op": "lt", "other_attribute_code": "price" } }
    ]
  }
```

Kontrola, która nie przejdzie, powoduje odrzucenie zapisu z `422 record_check_failed`. Kontrole mogą też sprawdzać powiązane rekordy. Zobacz [Walidacja](/pl/builders/validation/#porównuj-atrybuty-za-pomocą-kontroli).

## Krok 9: udostępnij atrybuty w mixinie

Gdy kilka schematów potrzebuje tych samych pól, np. metadanych SEO, umieść je w mixinie:

```yaml
format_version: 1
code: seo
name: SEO fields
kind: mixin

attributes:
  - code: meta_title
    value_type: string

  - code: meta_description
    value_type: string
```

Opublikuj go, a następnie dodaj do `product` jako include i wybierz potrzebne atrybuty:

```yaml
includes:
  - alias: seo
    code: seo
    version: 1

attributes:
  - code: meta_title
    from: seo.meta_title

  - code: meta_description
    from: seo.meta_description
```

Include przypina konkretną wersję mixinu. Opublikowanie wersji 2 `seo` nie zmienia `product`, dopóki nie opublikujesz nowej wersji `product`, której include wskazuje wersję 2. Atrybuty dodane w wersji 2 też nie pojawią się same: każdy trzeba wybrać przez `from`. Edytor oznacza include, którego mixin ma atrybuty niewybrane przez schemat, a szybka poprawka (Ctrl+. lub Command+.) je dodaje.

## Krok 10: kontroluj cykl życia rekordu

[Status](/pl/builders/validation/#statusy) może nie tylko ograniczać dostępne przejścia. W dokumentach kontrolowanych, inspekcjach czy ocenach może też decydować, kto może wykonać przejście, zamrażać rekord, gdy jest już ostateczny, wiązać zatwierdzenie z dokładnie tą treścią, którą przejrzano, i zachowywać wydane pliki przez okres retencji:

```yaml
attributes:
  - code: status
    value_type: string
    value_schema: |-
      {
        "type": "string",
        "enum": ["draft", "review", "approved", "released"],
        "x-attricat-status": {
          "version": 1,
          "options": [
            { "code": "draft", "label": "Draft" },
            { "code": "review", "label": "In review" },
            { "code": "approved", "label": "Approved",
              "approval": { "covers": ["title", "procedure"], "void_to": "review" } },
            { "code": "released", "label": "Released", "color": "success",
              "lock": "all", "retention_days": 3650 }
          ],
          "transitions": [
            { "from": null, "to": "draft" },
            { "from": "draft", "to": "review", "code": "submit" },
            { "from": "review", "to": "approved", "code": "approve",
              "roles": ["reviewer"], "separate_from": ["submit"] },
            { "from": "approved", "to": "released", "code": "release",
              "permission": "records.publish" },
            { "from": "released", "to": "draft", "code": "correct",
              "roles": ["owner", "admin"] }
          ]
        }
      }
```

W tym przykładzie:

- Osoba, która przesłała dokument do przeglądu, nie może go też zatwierdzić, a zatwierdzać mogą tylko osoby z rolą `reviewer`. Wydanie wymaga `records.publish`.
- Edycja tytułu lub procedury zatwierdzonego dokumentu unieważnia zatwierdzenie i odsyła dokument z powrotem do przeglądu.
- Wydany dokument jest tylko do odczytu, nie można go usunąć, a jego pliki są zachowywane przez dziesięć lat. Właściciele i administratorzy poprawiają go przejściem `correct`, a potem edytują.

Działanie każdej z tych kontroli opisuje sekcja [Kontroluj cykl życia rekordu](/pl/builders/validation/#kontroluj-cykl-życia-rekordu), a wszystkie klucze sekcja [Statusy](/pl/reference/blueprint/#statusy).

## Wersje a istniejące rekordy

Każdy rekord pamięta dokładną wersję schematu, z którą został utworzony. Gdy opublikujesz wersję 2 schematu `product`, istniejące produkty pozostają przy wersji 1: ich wartości i walidacja zachowują znaczenie z chwili zapisu.

Attricat oznacza je wtedy jako nieaktualne i proponuje migrację. Wersje, które tylko dodają opcjonalne atrybuty lub usuwają atrybuty, można migrować zbiorczo; wartości usuniętych atrybutów są archiwizowane. Zmiany, które zmieniają typ lub inne ustawienia istniejącego atrybutu, zmieniają `record_schema` albo dodają atrybuty wymagane, wymagają decyzji dla każdego rekordu. Zobacz [Wersje i migracja](/pl/builders/revisions/).

Dwie praktyki oszczędzają później kłopotów:

- Nigdy nie używaj ponownie kodu atrybutu w innym znaczeniu w późniejszej wersji. Zamiast tego dodaj nowy kod.
- Dodawaj atrybuty zamiast je zmieniać. Wersje, które tylko dodają, migrują się bez niczyjej pomocy.

## Więcej możliwości

Schemat może też zawierać:

- [Atrybuty statusu](/pl/builders/validation/#statusy) z dozwolonymi przejściami i [przetłumaczonymi etykietami](/pl/builders/translations/#etykiety-statusów-i-list-wyboru).
- [Politykę publikacji](/pl/guides/publishing/#zachowaj-publikację-po-zaufanych-edycjach), która pozwala zaufanym rolom edytować bez cofania zatwierdzeń w kanałach.
- [Zadania konektorów](/pl/reference/blueprint/#zadania-konektorów), które importują lub eksportują rekordy przez rozszerzenie konektora.
- Atrybuty, których typ pochodzi z [rozszerzenia](/pl/reference/blueprint/#typy-atrybutów-z-rozszerzeń).
- [Karty i akcje rozszerzeń](/pl/builders/views/#rozszerzenia-na-stronach-rekordów-i-w-przeglądarce-rekordów) na stronach rekordów i w Przeglądarce rekordów.

[Reguły jakości danych](/pl/builders/rules/) tworzy się osobno, poza schematem. Reguła oznacza problemy w rekordach schematu, np. brak tytułu, i może [odrzucać](/pl/builders/rules/#egzekwowanie-reguły) zapisy lub zmiany statusu, które ją naruszają.
