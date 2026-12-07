---
title: Szybki start
description: Zbuduj mały katalog z dwoma powiązanymi schematami, kontekstem i opublikowanym produktem.
---

Ten przewodnik zajmuje około piętnastu minut. Utworzysz schemat kategorii i schemat produktu, dodasz produkt w dwóch językach i opublikujesz go w kanale.

Potrzebujesz obszaru roboczego, w którym masz rolę właściciela lub administratora. Aby wypróbować Attricat na własnym komputerze, uruchom `curl -fsSL https://docs.attricat.com/install.sh | sh` i zaloguj się danymi, które wypisze. Szczegóły znajdziesz w sekcji [Wypróbuj na swoim komputerze](/pl/operate/deployment/#wypróbuj-na-swoim-komputerze).

## 1. Utwórz schemat kategorii

Otwórz **Zarządzanie → Schematy → Nowy schemat** i wklej:

```yaml
format_version: 1
code: category
name: Category
kind: record

attributes:
  - code: name
    value_type: string

  - code: parent
    value_type: relationship
    target_blueprint: category
    tree: true
    context_editable: default

views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
```

Zapisz go, a następnie **Opublikuj** wersję 1.

`parent` wskazuje na inną kategorię, a `tree: true` czyni z kategorii drzewo, więc filtr po kategorii obejmuje też wszystko, co znajduje się pod nią. Wszystkie konteksty mają jedno wspólne drzewo, więc `parent` wymaga `context_editable: default`. `kind: record` oznacza, że schemat ma własne rekordy; `mixin` tylko udostępnia atrybuty innym schematom.

## 2. Utwórz schemat produktu

Utwórz drugi schemat:

```yaml
format_version: 1
code: product
name: Product
kind: record
record_schema: '{"type":"object","required":["sku","title"]}'

attributes:
  - code: sku
    value_type: string
    context_editable: default

  - code: title
    value_type: string

  - code: price
    value_type: number
    value_schema: '{"type":"number","minimum":0}'

  - code: categories
    value_type: relationship
    target_blueprint: category

views:
  dropdown_option:
    type: dropdown_option
    fields: [title, sku]
    separator: ' / '
  table:
    type: table
    columns:
      - {field: sku, label: SKU}
      - {field: title}
      - {field: price}
```

Opublikuj go.

`record_schema` wymaga, aby każdy produkt miał `sku` i `title`. To klucz najwyższego poziomu z tym samym wcięciem co `attributes`. Wcięty pod ostatnim atrybutem stałby się częścią tego atrybutu.

## 3. Dodaj kategorie

Otwórz **Przeglądarkę rekordów**, wybierz **Category** i dwukrotnie użyj **Utwórz rekord**:

1. `name` = *Apparel*
2. `name` = *Shirts*, `parent` = *Apparel*

## 4. Dodaj produkt

Wybierz **Product** w Przeglądarce i utwórz jeden produkt:

- `sku` = *SH-0001*
- `title` = *Linen shirt*
- `price` = *49*
- `categories` = *Shirts*

Spróbuj zapisać produkt bez tytułu: schemat rekordu go odrzuci. Spróbuj ustawić cenę *-1*: schemat wartości ją odrzuci.

## 5. Dodaj kontekst

Otwórz **Zarządzanie → Konteksty → Utwórz kontekst**. Utwórz `PL` pod korzeniem, z metadanymi `{"language": "pl"}`.

Otwórz produkt i wybierz kartę `PL` w sekcji **Dane**. Każde pole pokazuje *Dziedziczone z kontekstu domyślnego*. Ustaw `title` na *Lniana koszula* i opuść pole, aby je zapisać. `sku` jest tu tylko do odczytu, ponieważ jest zarządzane w kontekście domyślnym.

W Przeglądarce otwórz **Zakres wyszukiwania**, czyli przycisk z suwakami obok selektora schematu, i przełączaj **Kontekst** między `default` a `PL`, aby zobaczyć zmianę tytułu.

## 6. Opublikuj w kanale

Otwórz **Zarządzanie → Eksporty** i włącz **Kanał eksportu** dla `PL`.

Po powrocie do produktu wybierz kontekst `PL`. Ikona globu na pasku narzędzi rekordu pokazuje *Nieopublikowano*. Wybierz **Akcje → Opublikuj**.

Teraz zmień cenę produktu i opuść pole. Attricat wycofuje publikację, a ikona znów pokazuje *Nieopublikowano*, ponieważ zatwierdzone wartości nie są już bieżące. Ponownie wybierz **Akcje → Opublikuj**, aby zatwierdzić zmianę.

## 7. Wypróbuj Przeglądarkę

Gdy masz już kilka produktów i kategorii:

- wyszukaj `categories.name:shirts`;
- w panelu **Przeglądaj według**, widocznym na szerokich ekranach, wybierz *Apparel*, aby uwzględnić wszystko, co się pod nią znajduje;
- użyj **Dodaj filtr** dla `price` mniejszej niż 50;
- użyj **Zapisz wyszukiwanie**, aby zachować wynik.

## Kolejne kroki

- [Tworzenie schematu](/pl/builders/blueprints/) omawia pliki, układy, mixiny i nie tylko.
- [Modelowanie katalogu](/pl/builders/modeling/) wyjaśnia, kiedy użyć rekordu, atrybutu, a kiedy kontekstu.
- [Administrowanie obszarem roboczym](/pl/operate/workspaces/) wyjaśnia, jak zaprosić zespół.
