// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package tesla

import (
	"context"
	_ "embed"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

const (
	// VehicleAppURI is the MCP App resource URI for the interactive Tesla vehicle card.
	VehicleAppURI = "ui://tesla/vehicle"
	// MCPAppMIMEType is the media type for embedded MCP App HTML resources.
	MCPAppMIMEType = "text/html;profile=mcp-app"
)

//go:embed app.html
var vehicleAppHTML string

func vehicleAppMeta() mcp.Meta {
	return mcp.Meta{"ui": map[string]any{"resourceUri": VehicleAppURI}}
}

func (s *Server) addResources(srv *mcp.Server) {
	srv.AddResource(&mcp.Resource{
		URI:         VehicleAppURI,
		Name:        "vehicle",
		Title:       "Tesla vehicle card",
		Description: "Interactive vehicle status, battery, climate, and lock controls.",
		MIMEType:    MCPAppMIMEType,
	}, func(context.Context, *mcp.ReadResourceRequest) (*mcp.ReadResourceResult, error) {
		return &mcp.ReadResourceResult{
			Contents: []*mcp.ResourceContents{{
				URI:      VehicleAppURI,
				MIMEType: MCPAppMIMEType,
				Text:     vehicleAppHTML,
			}},
		}, nil
	})
}
