// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package localapi

import (
	"context"
	_ "embed"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

const (
	// ChatAppURI is the MCP App resource URI for the interactive Courier chat and message view.
	ChatAppURI = "ui://courier/chat"
	// MCPAppMIMEType is the media type for embedded MCP App HTML resources.
	MCPAppMIMEType = "text/html;profile=mcp-app"
)

//go:embed chat_app.html
var chatAppHTML string

func chatAppMeta() mcp.Meta {
	return mcp.Meta{"ui": map[string]any{"resourceUri": ChatAppURI}}
}

func (s *Server) addResources(srv *mcp.Server) {
	srv.AddResource(&mcp.Resource{
		URI:         ChatAppURI,
		Name:        "chat",
		Title:       "Vitruvian Courier Chat",
		Description: "Interactive chat summary, message timeline, search results, quick-reply composer, and focus app action.",
		MIMEType:    MCPAppMIMEType,
	}, func(context.Context, *mcp.ReadResourceRequest) (*mcp.ReadResourceResult, error) {
		return &mcp.ReadResourceResult{
			Contents: []*mcp.ResourceContents{{
				URI:      ChatAppURI,
				MIMEType: MCPAppMIMEType,
				Text:     chatAppHTML,
			}},
		}, nil
	})
}
