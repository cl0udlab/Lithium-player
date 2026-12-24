# 建置 context 是 repo 根目錄:
#   docker build -f frontend/web/Dockerfile .
FROM node:22 AS builder

WORKDIR /app

RUN npm i -g pnpm@11

COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY packages/ui/package.json packages/ui/
COPY frontend/web/package.json frontend/web/.npmrc frontend/web/
RUN pnpm install --frozen-lockfile --filter web...

COPY packages/ui packages/ui
COPY frontend/web frontend/web

RUN pnpm --filter web build
RUN pnpm --filter web deploy --prod --legacy /deploy

FROM node:22-alpine AS deployer

COPY --from=builder /app/frontend/web/build build/
COPY --from=builder /deploy/node_modules node_modules/
COPY --from=builder /deploy/package.json package.json

EXPOSE 3000
ENV NODE_ENV=production
CMD [ "node", "build" ]
