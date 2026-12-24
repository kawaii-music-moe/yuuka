import { createRouter, createWebHistory } from "vue-router";
import { selectKnownAgent } from "./api/agents";
import { routes } from "./routes";

const router = createRouter({
	history: createWebHistory(import.meta.env.BASE_URL),
	routes,
});

// 通知から開いたとき（`/chat?agent=<Bot の ID>`）は、その通知を出したエージェントに切り替える。
router.beforeEach((to) => {
	const { agent, ...query } = to.query;
	if (agent === undefined) return true;
	if (typeof agent === "string") selectKnownAgent(agent);
	return { path: to.path, query, replace: true };
});

export default router;
