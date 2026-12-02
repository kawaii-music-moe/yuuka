import { expectTypeOf, it } from "vitest";
import type { PersonaRecord, TodoRecord, TodoWithSubtasks } from "./types";
import type { JsonWire } from "./wire";

it("maps JSON integer fields recursively without changing other wire fields", () => {
	expectTypeOf<
		JsonWire<{ id: bigint; children: { id: bigint | null }[] }>
	>().toEqualTypeOf<{ id: number; children: { id: number | null }[] }>();
	expectTypeOf<TodoRecord["tags"]>().toEqualTypeOf<string[]>();
	expectTypeOf<
		TodoWithSubtasks["subtasks"][number]["id"]
	>().toEqualTypeOf<number>();
	expectTypeOf<PersonaRecord["is_public"]>().toEqualTypeOf<boolean>();
});
